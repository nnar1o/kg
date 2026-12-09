//! Snapshot-aware search session and the ranked/strict pipeline.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::app::contract::{AppError, AppResult};
use crate::graph::{GraphFile, Node, Note};
use crate::output::{ScoreBreakdownResult, evaluate_find};

use super::explain::{
    ByteRange, Evidence, EvidenceKind, EvidenceScope, FieldKind, HitExplanation, ModeTrace,
};
use super::filters::{SortRow, compare_sort, filter_node, page_bounds};
use super::terms::{direct_eligible, excluded, matched_group_indices, prepare_terms};
use super::{
    Coverage, ExplainLevel, ExplanationStatus, MatchMode, QuerySpec, ScoreOrigin, ScoreSummary,
    SearchHit, SearchOptions, SearchPage, SearchRequest, SearchResponse, SearchWarning, SnapshotId,
    SortKey,
};

/// Immutable snapshot: owned graph plus lookup indices.
pub struct SnapshotView {
    id: SnapshotId,
    graph: GraphFile,
    node_index: HashMap<String, usize>,
    incident: HashMap<String, Vec<usize>>,
    note_index: HashMap<String, Vec<usize>>,
}

impl SnapshotView {
    pub fn build(path: PathBuf, graph: GraphFile) -> Self {
        let bytes = serde_json::to_vec(&graph).unwrap_or_default();
        let source_fingerprint = crate::fingerprint::content_fingerprint(&bytes);
        let build_fingerprint = source_fingerprint.clone();
        let id = SnapshotId {
            canonical_path: path,
            source_fingerprint,
            build_fingerprint,
        };
        let mut node_index = HashMap::new();
        for (idx, node) in graph.nodes.iter().enumerate() {
            node_index.insert(node.id.clone(), idx);
        }
        let mut incident: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, edge) in graph.edges.iter().enumerate() {
            incident
                .entry(edge.source_id.clone())
                .or_default()
                .push(idx);
            if edge.target_id != edge.source_id {
                incident
                    .entry(edge.target_id.clone())
                    .or_default()
                    .push(idx);
            }
        }
        let mut note_index: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, note) in graph.notes.iter().enumerate() {
            note_index
                .entry(note.node_id.clone())
                .or_default()
                .push(idx);
        }
        Self {
            id,
            graph,
            node_index,
            incident,
            note_index,
        }
    }

    pub fn id(&self) -> &SnapshotId {
        &self.id
    }

    pub fn graph(&self) -> &GraphFile {
        &self.graph
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.node_index.get(id).map(|idx| &self.graph.nodes[*idx])
    }

    pub fn incident_edges(&self, id: &str) -> &[usize] {
        self.incident.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn note_indices(&self, id: &str) -> &[usize] {
        self.note_index.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn notes_for(&self, id: &str) -> Vec<&Note> {
        self.note_indices(id)
            .iter()
            .map(|idx| &self.graph.notes[*idx])
            .collect()
    }
}

/// A read-only search session bound to one immutable snapshot.
pub struct SearchSession {
    snapshot: Arc<SnapshotView>,
    index: Option<crate::index::Bm25Index>,
}

impl SearchSession {
    /// Open a session for a named graph using the configured backend.
    pub fn open(cwd: &Path, graph: &str, force_legacy_json: bool) -> AppResult<Self> {
        let graph_root = crate::default_graph_root(cwd);
        let store = crate::storage::graph_store(cwd, &graph_root, force_legacy_json)
            .map_err(|error| AppError::graph_required(format!("{error:#}")))?;
        let path = store
            .resolve_graph_path(graph)
            .map_err(|error| AppError::not_found(format!("{error:#}")))?;
        let graph_file = store
            .load_graph(&path)
            .map_err(|error| AppError::io(format!("{error:#}")))?;
        Ok(Self::from_graph(path, graph_file))
    }

    /// Open a session without any write side effects: no JSON->kg migration,
    /// no in-place legacy upgrade and no derived sidecar refresh. The redb
    /// handle is released as soon as the graph is loaded into memory.
    pub fn open_readonly(cwd: &Path, graph: &str, force_legacy_json: bool) -> AppResult<Self> {
        let graph_root = crate::default_graph_root(cwd);
        let store = crate::storage::graph_store(cwd, &graph_root, force_legacy_json)
            .map_err(|error| AppError::graph_required(format!("{error:#}")))?;
        let path = store
            .resolve_graph_path_readonly(graph)
            .map_err(|error| AppError::not_found(format!("{error:#}")))?;
        let graph_file = store
            .load_graph_readonly(&path)
            .map_err(|error| AppError::io(format!("{error:#}")))?;
        Ok(Self::from_graph(path, graph_file))
    }

    /// Build a session from an already loaded graph (app dispatch / tests).
    pub fn from_graph(path: PathBuf, graph: GraphFile) -> Self {
        Self {
            snapshot: Arc::new(SnapshotView::build(path, graph)),
            index: None,
        }
    }

    pub fn snapshot(&self) -> Arc<SnapshotView> {
        self.snapshot.clone()
    }

    /// Evaluate every query in the request, one ordered page each.
    pub fn search(&mut self, request: &SearchRequest) -> AppResult<SearchResponse> {
        let mut pages = Vec::new();
        let mut warnings = Vec::new();
        for query in &request.queries {
            pages.push(self.search_one(query, &request.options, &mut warnings)?);
        }
        Ok(SearchResponse {
            snapshot: self.snapshot.id().clone(),
            pages,
            warnings,
        })
    }

    /// One visible, filtered, paginated page without textual scoring.
    pub fn browse(&self, options: &SearchOptions, offset: usize) -> AppResult<SearchResponse> {
        let graph = self.snapshot.graph();
        let visible = |node: &Node| options.include_features || node.r#type != "Feature";
        let matched_total = graph.nodes.iter().filter(|node| visible(node)).count();
        let mut rows: Vec<&Node> = graph
            .nodes
            .iter()
            .filter(|node| visible(node) && filter_node(node, &options.filters))
            .collect();
        let total = rows.len();
        rows.sort_by(|left, right| {
            compare_sort(
                SortRow {
                    node: left,
                    score: 0,
                    connections: self.snapshot.incident_edges(&left.id).len(),
                },
                SortRow {
                    node: right,
                    score: 0,
                    connections: self.snapshot.incident_edges(&right.id).len(),
                },
                if options.sort == SortKey::Score {
                    SortKey::Score
                } else {
                    options.sort
                },
            )
        });
        let (start, end, returned) = page_bounds(total, offset, options.limit);
        let hits = rows[start..end]
            .iter()
            .map(|node| SearchHit {
                id: node.id.clone(),
                score: None,
                origin: None,
                summary: None,
                explanation: None,
                explanation_status: ExplanationStatus::NotApplicable,
            })
            .collect();
        Ok(SearchResponse {
            snapshot: self.snapshot.id().clone(),
            pages: vec![SearchPage {
                query: String::new(),
                matched_total,
                total,
                returned,
                offset,
                hits,
                groups: Vec::new(),
                weights: None,
            }],
            warnings: Vec::new(),
        })
    }

    fn search_one(
        &mut self,
        query: &QuerySpec,
        options: &SearchOptions,
        warnings: &mut Vec<SearchWarning>,
    ) -> AppResult<SearchPage> {
        let terms = prepare_terms(&query.text, &options.exclude, options.match_mode);
        let evaluation = evaluate_find(
            self.snapshot.graph(),
            &query.text,
            usize::MAX,
            options.include_features,
            options.include_metadata,
            options.mode,
            self.index.as_ref(),
            options.tune.as_ref(),
        );
        let lexical: HashMap<String, i64> = evaluation
            .rows
            .iter()
            .map(|row| (row.node.id.clone(), row.score))
            .collect();

        let visible = |node: &Node| options.include_features || node.r#type != "Feature";
        let mut eligible: Vec<(&Node, i64, ScoreOrigin)> = Vec::new();
        match options.match_mode {
            MatchMode::Ranked => {
                for row in &evaluation.rows {
                    if !visible(&row.node) {
                        continue;
                    }
                    if !terms.exclusions.is_empty() {
                        let notes = self.snapshot.notes_for(&row.node.id);
                        if excluded(&row.node, &notes, &terms.exclusions) {
                            continue;
                        }
                    }
                    eligible.push((&row.node, row.score, ScoreOrigin::Lexical));
                }
            }
            MatchMode::Any | MatchMode::All | MatchMode::Phrase => {
                for node in &self.snapshot.graph().nodes {
                    if !visible(node) {
                        continue;
                    }
                    let notes = self.snapshot.notes_for(&node.id);
                    if !direct_eligible(node, &notes, &terms, options.match_mode) {
                        continue;
                    }
                    let (score, origin) = match lexical.get(&node.id) {
                        Some(score) => (*score, ScoreOrigin::Lexical),
                        None => (0, ScoreOrigin::RuleOnly),
                    };
                    eligible.push((node, score, origin));
                }
            }
            MatchMode::ExactId => {
                if let Some(node) = resolve_exact_id(&self.snapshot, &query.text)?
                    && visible(node)
                {
                    eligible.push((node, 1000, ScoreOrigin::ExactId));
                }
            }
        }

        let matched_total = eligible.len();

        // Validity filter: an unparseable node date fails the predicate and is
        // reported once as a bounded warning.
        if options.filters.valid_at.is_some() {
            let invalid = eligible
                .iter()
                .filter(|(node, _, _)| {
                    !node.properties.valid_from.trim().is_empty()
                        && crate::time_util::normalize_validity_timestamp(
                            node.properties.valid_from.trim(),
                        )
                        .is_none()
                        || !node.properties.valid_to.trim().is_empty()
                            && crate::time_util::normalize_validity_timestamp(
                                node.properties.valid_to.trim(),
                            )
                            .is_none()
                })
                .count();
            if invalid > 0 {
                warnings.push(SearchWarning {
                    code: "invalid_validity".to_owned(),
                    message: format!("{invalid} node(s) have an invalid validity date"),
                });
            }
        }

        eligible.retain(|(node, _, _)| filter_node(node, &options.filters));
        let total = eligible.len();

        let connections = |node: &Node| self.snapshot.incident_edges(&node.id).len();
        eligible.sort_by(|left, right| {
            compare_sort(
                SortRow {
                    node: left.0,
                    score: left.1,
                    connections: connections(left.0),
                },
                SortRow {
                    node: right.0,
                    score: right.1,
                    connections: connections(right.0),
                },
                options.sort,
            )
        });

        let (start, end, returned) = page_bounds(total, query.offset, options.limit);
        let mut hits = Vec::with_capacity(returned);
        for (node, score, origin) in &eligible[start..end] {
            let notes = self.snapshot.notes_for(&node.id);
            let summary = match options.explain {
                ExplainLevel::None => None,
                _ => Some(build_summary(
                    &terms.groups,
                    node,
                    &notes,
                    *score,
                    *origin,
                    options.explain,
                )),
            };
            hits.push(SearchHit {
                id: node.id.clone(),
                score: Some(*score),
                origin: Some(*origin),
                summary,
                explanation: None,
                explanation_status: if options.explain == ExplainLevel::Full {
                    ExplanationStatus::Available
                } else {
                    ExplanationStatus::NotRequested
                },
            });
        }

        Ok(SearchPage {
            query: query.text.clone(),
            matched_total,
            total,
            returned,
            offset: query.offset,
            hits,
            groups: terms.groups.clone(),
            weights: if options.explain == ExplainLevel::None {
                None
            } else {
                Some(super::explain::WeightConfig::baseline())
            },
        })
    }

    /// Bounded evidence for one returned hit on its own snapshot page.
    pub fn explain_hit(&self, page: &SearchPage, node_id: &str) -> AppResult<HitExplanation> {
        let hit = page
            .hits
            .iter()
            .find(|hit| hit.id == node_id)
            .ok_or_else(|| {
                AppError::invalid_argument(format!(
                    "hit {node_id} is not part of this page (stale or unknown)"
                ))
            })?;
        let node = self
            .snapshot
            .node(&hit.id)
            .ok_or_else(|| AppError::not_found(format!("node not found: {node_id}")))?;
        let notes = self.snapshot.notes_for(&node.id);
        let phrase = || {
            super::terms::tokenize_atoms(&page.query)
                .iter()
                .map(|atom| super::terms::normalize_atom(&atom.raw))
                .collect::<Vec<_>>()
        };
        let query_atoms = phrase();
        let mut evidence = Vec::new();
        if !query_atoms.is_empty() {
            let fields = direct_field_texts(node, &notes);
            for (kind, text, note_id, field_index) in fields {
                if let Some(span) = first_atom_span(text, &query_atoms[0]) {
                    evidence.push(Evidence {
                        kind: EvidenceKind::Normalized,
                        scope: EvidenceScope::Direct,
                        field: kind,
                        node_id: node.id.clone(),
                        note_id,
                        field_index,
                        group_indices: vec![0],
                        excerpt: excerpt(text, span),
                        spans: vec![span],
                    });
                }
                if evidence.len() >= 20 {
                    break;
                }
            }
        }
        let omitted_count = evidence.len().saturating_sub(20);
        if evidence.len() > 20 {
            evidence.truncate(20);
        }
        Ok(HitExplanation {
            evidence,
            omitted_count,
        })
    }
}

fn build_summary(
    groups: &[super::TermGroup],
    node: &Node,
    notes: &[&Note],
    score: i64,
    origin: ScoreOrigin,
    _level: ExplainLevel,
) -> ScoreSummary {
    let matched = matched_group_indices(node, notes, groups);
    let coverage = Coverage {
        matched_group_indices: matched.clone(),
        neighbor_group_indices: Vec::new(),
        total_groups: groups.len(),
    };
    let trace = match origin {
        ScoreOrigin::RuleOnly | ScoreOrigin::ExactId => Some(ModeTrace::Rule { reason: origin }),
        // Aggregate trace only: the shared scorer does not expose per-component
        // splits here, so we report the actual retained score, not invented
        // fuzzy/BM25 sub-values.
        ScoreOrigin::Lexical => Some(ModeTrace::Hybrid(super::explain::HybridTrace {
            fuzzy: None,
            bm25: Some(super::explain::Bm25Trace {
                self_score: score as f64,
                best_neighbor_score: 0.0,
                winning_neighbor_id: None,
                fact_volume_factor: 1.0,
                lexical_boost: 0,
                proximity_boost: 0,
                raw_total: score as f64,
            }),
            normalized_fuzzy: 0.0,
            normalized_bm25: score as f64,
            effective_fuzzy_weight: 0.35,
            effective_bm25_weight: 0.55,
            combined_raw: score as f64,
        })),
    };
    ScoreSummary {
        origin,
        breakdown: ScoreBreakdownResult {
            raw_relevance: if matches!(origin, ScoreOrigin::Lexical) {
                1.0
            } else {
                0.0
            },
            normalized_relevance: score,
            lexical_boost: 0,
            importance_boost: 0,
            authority_raw: 0,
            authority_applied: 0,
            authority_cap: 30,
        },
        coverage,
        trace,
    }
}

fn resolve_exact_id<'a>(snapshot: &'a SnapshotView, raw: &str) -> AppResult<Option<&'a Node>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_argument("empty exact-id query"));
    }
    if let Some((head, suffix)) = trimmed.split_once(':')
        && (head.is_empty() || suffix.is_empty())
    {
        return Err(AppError::invalid_argument(format!(
            "malformed node id: {raw}"
        )));
    }
    if let Some(node) = snapshot.node(trimmed) {
        return Ok(Some(node));
    }
    let target = crate::validate::normalize_node_id(trimmed);
    let matches: Vec<&Node> = snapshot
        .graph()
        .nodes
        .iter()
        .filter(|node| crate::validate::normalize_node_id(&node.id) == target)
        .collect();
    match matches.len() {
        0 => Ok(None),
        1 => Ok(Some(matches[0])),
        _ => Err(AppError::invalid_argument(format!(
            "conflicting normalized node IDs for exact-id query: {raw}"
        ))),
    }
}

fn direct_field_texts<'a>(
    node: &'a Node,
    notes: &[&'a Note],
) -> Vec<(FieldKind, &'a str, Option<String>, Option<usize>)> {
    let mut fields = Vec::new();
    fields.push((FieldKind::Id, node.id.as_str(), None, None));
    fields.push((FieldKind::Name, node.name.as_str(), None, None));
    for (idx, alias) in node.properties.alias.iter().enumerate() {
        fields.push((FieldKind::Alias, alias.as_str(), None, Some(idx)));
    }
    fields.push((
        FieldKind::Description,
        node.properties.description.as_str(),
        None,
        None,
    ));
    for (idx, fact) in node.properties.key_facts.iter().enumerate() {
        fields.push((FieldKind::Fact, fact.as_str(), None, Some(idx)));
    }
    for note in notes {
        fields.push((
            FieldKind::NoteBody,
            note.body.as_str(),
            Some(note.id.clone()),
            None,
        ));
        for (idx, tag) in note.tags.iter().enumerate() {
            fields.push((
                FieldKind::NoteTag,
                tag.as_str(),
                Some(note.id.clone()),
                Some(idx),
            ));
        }
    }
    fields
}

fn first_atom_span(text: &str, atom: &str) -> Option<ByteRange> {
    if atom.is_empty() {
        return None;
    }
    crate::search::terms::tokenize_atoms(text)
        .into_iter()
        .find(|candidate| crate::search::terms::normalize_atom(&candidate.raw) == atom)
        .map(|candidate| ByteRange {
            start: candidate.start,
            end: candidate.end,
        })
}

fn excerpt(text: &str, span: ByteRange) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 200 {
        return text.to_owned();
    }
    let start_chars = text[..span.start.min(text.len())].chars().count();
    let begin = start_chars.saturating_sub(40);
    let slice: String = chars.iter().skip(begin).take(200).collect();
    slice
}
