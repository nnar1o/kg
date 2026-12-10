//! Snapshot-aware search session and the ranked/strict pipeline.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::app::contract::{AppError, AppResult};
use crate::graph::{GraphFile, Node, Note};
use crate::output::{FindContext, ScoreBreakdownResult, evaluate_find_with_context};

use super::explain::{
    ByteRange, Evidence, EvidenceKind, EvidenceScope, FieldKind, HitExplanation, ModeTrace,
};
use super::filters::{SortRow, compare_sort, filter_node, page_bounds};
use super::terms::{
    direct_eligible, excluded, matched_group_indices, meaningful_groups, name_or_alias_equals,
    normalized_seq, prepare_terms,
};
use super::{
    Coverage, ExplainLevel, ExplanationStatus, MatchMode, MatchReason, QuerySpec, ScoreOrigin,
    ScoreSummary, SearchHit, SearchOptions, SearchPage, SearchRequest, SearchResponse,
    SearchWarning, SnapshotId, SortKey,
};

/// Test-only counter for lazy BM25 index builds per session snapshot.
#[cfg(test)]
pub(crate) mod index_counter {
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn record() {
        COUNT.with(|count| count.set(count.get() + 1));
    }

    pub(crate) fn take() -> usize {
        COUNT.with(|count| count.replace(0))
    }
}

/// Immutable snapshot: owned graph plus lookup indices.
pub struct SnapshotView {
    id: SnapshotId,
    graph: GraphFile,
    node_index: HashMap<String, usize>,
    incident: HashMap<String, Vec<usize>>,
    note_index: HashMap<String, Vec<usize>>,
    /// Snapshot-owned find context (ID/edge/note indices) built once and
    /// shared by every search/evaluation on this snapshot.
    find_context: FindContext,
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
        let find_context = FindContext::build(&graph);
        Self {
            id,
            graph,
            node_index,
            incident,
            note_index,
            find_context,
        }
    }

    pub fn id(&self) -> &SnapshotId {
        &self.id
    }

    /// Snapshot-owned find context shared across searches on this snapshot.
    pub fn find_context(&self) -> &FindContext {
        &self.find_context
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

    /// Neighbor nodes for `id` (read-only, for TUI/details), deduplicated
    /// and sorted by node id via the snapshot find context.
    pub fn relations(&self, id: &str) -> Vec<&Node> {
        match self.find_context.node_index(id) {
            Some(node_idx) => self
                .find_context
                .neighbor_indices(node_idx)
                .iter()
                .map(|&idx| &self.graph.nodes[idx])
                .collect(),
            None => Vec::new(),
        }
    }

    /// Outgoing edge indices for `id` (read-only).
    pub fn outgoing_edges(&self, id: &str) -> &[usize] {
        match self.find_context.node_index(id) {
            Some(node_idx) => self.find_context.outgoing_edge_indices(node_idx),
            None => &[],
        }
    }

    /// Incoming edge indices for `id` (read-only).
    pub fn incoming_edges(&self, id: &str) -> &[usize] {
        match self.find_context.node_index(id) {
            Some(node_idx) => self.find_context.incoming_edge_indices(node_idx),
            None => &[],
        }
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
            .map_err(|error| AppError::graph_not_found(format!("{error:#}")))?;
        let graph_file = store
            .load_graph(&path)
            .map_err(|error| AppError::io(format!("{error:#}")))?
            .graph;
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
            .map_err(|error| AppError::graph_not_found(format!("{error:#}")))?;
        let graph_file = store
            .load_graph_readonly(&path)
            .map_err(|error| AppError::io(format!("{error:#}")))?
            .graph;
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
                match_reason: None,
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
        // Build the BM25 index lazily once per snapshot and reuse it across
        // searches and mode/filter changes (never rebuilt per query).
        if matches!(
            options.mode,
            crate::output::FindMode::Bm25 | crate::output::FindMode::Hybrid
        ) && self.index.is_none()
        {
            #[cfg(test)]
            index_counter::record();
            self.index = Some(crate::index::Bm25Index::build(self.snapshot.graph()));
        }
        let evaluation = evaluate_find_with_context(
            self.snapshot.graph(),
            self.snapshot.find_context(),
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
        let lexical_score = |node: &Node| match lexical.get(&node.id) {
            Some(score) => (*score, ScoreOrigin::Lexical),
            None => (0, ScoreOrigin::RuleOnly),
        };
        struct Eligible<'a> {
            node: &'a Node,
            score: i64,
            origin: ScoreOrigin,
            tier: u8,
            reason: Option<MatchReason>,
        }
        let mut eligible: Vec<Eligible<'_>> = Vec::new();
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
                    eligible.push(Eligible {
                        node: &row.node,
                        score: row.score,
                        origin: ScoreOrigin::Lexical,
                        tier: 0,
                        reason: None,
                    });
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
                    let (score, origin) = lexical_score(node);
                    eligible.push(Eligible {
                        node,
                        score,
                        origin,
                        tier: 0,
                        reason: None,
                    });
                }
            }
            MatchMode::ExactId => {
                if let Some(node) = resolve_exact_id(&self.snapshot, &query.text)?
                    && visible(node)
                {
                    eligible.push(Eligible {
                        node,
                        score: 1000,
                        origin: ScoreOrigin::ExactId,
                        tier: 0,
                        reason: None,
                    });
                }
            }
            MatchMode::Agent => {
                if let Some(resolved) = agent_canonical_node(self.snapshot.as_ref(), &query.text) {
                    // Syntactically canonical ID: the resolver decides.
                    // Ambiguity propagates as a conflict; unknown IDs yield
                    // no matches and no fuzzy rescue.
                    if let Some(node) = resolved?
                        && visible(node)
                    {
                        eligible.push(Eligible {
                            node,
                            score: 1000,
                            origin: ScoreOrigin::ExactId,
                            tier: 0,
                            reason: Some(MatchReason::ExactId),
                        });
                    }
                } else {
                    let mut agent_terms = terms.clone();
                    agent_terms.groups = meaningful_groups(&terms.groups);
                    let seq = normalized_seq(query.text.trim());
                    for node in &self.snapshot.graph().nodes {
                        if !visible(node) {
                            continue;
                        }
                        let notes = self.snapshot.notes_for(&node.id);
                        if excluded(node, &notes, &terms.exclusions) {
                            continue;
                        }
                        if name_or_alias_equals(node, &seq) {
                            let (score, origin) = lexical_score(node);
                            eligible.push(Eligible {
                                node,
                                score,
                                origin,
                                tier: 1,
                                reason: Some(MatchReason::ExactNameOrAlias),
                            });
                        } else if !agent_terms.groups.is_empty()
                            && direct_eligible(node, &notes, &agent_terms, MatchMode::Agent)
                        {
                            let (score, origin) = lexical_score(node);
                            eligible.push(Eligible {
                                node,
                                score,
                                origin,
                                tier: 2,
                                reason: Some(MatchReason::DirectAll),
                            });
                        }
                    }
                }
            }
        }

        let matched_total = eligible.len();

        // Validity filter: an unparseable node date fails the predicate and is
        // reported once as a bounded warning.
        if options.filters.valid_at.is_some() {
            let invalid = eligible
                .iter()
                .filter(|row| {
                    let node = row.node;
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

        eligible.retain(|row| filter_node(row.node, &options.filters));
        let total = eligible.len();

        let connections = |node: &Node| self.snapshot.incident_edges(&node.id).len();
        eligible.sort_by(|left, right| {
            // Agent tier ordering applies only to the default score sort;
            // explicit shared sorts keep their documented semantics.
            if options.match_mode == MatchMode::Agent && options.sort == SortKey::Score {
                left.tier
                    .cmp(&right.tier)
                    .then_with(|| right.score.cmp(&left.score))
                    .then_with(|| left.node.id.cmp(&right.node.id))
            } else {
                compare_sort(
                    SortRow {
                        node: left.node,
                        score: left.score,
                        connections: connections(left.node),
                    },
                    SortRow {
                        node: right.node,
                        score: right.score,
                        connections: connections(right.node),
                    },
                    options.sort,
                )
            }
        });

        let (start, end, returned) = page_bounds(total, query.offset, options.limit);
        let mut hits = Vec::with_capacity(returned);
        for row in &eligible[start..end] {
            let (node, score, origin) = (row.node, row.score, row.origin);
            let notes = self.snapshot.notes_for(&node.id);
            let summary = match options.explain {
                ExplainLevel::None => None,
                _ => Some(build_summary(
                    &terms.groups,
                    node,
                    &notes,
                    score,
                    origin,
                    options.explain,
                )),
            };
            hits.push(SearchHit {
                id: node.id.clone(),
                score: Some(score),
                origin: Some(origin),
                match_reason: row.reason,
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
            .ok_or_else(|| AppError::node_not_found(format!("node not found: {node_id}")))?;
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

/// Whether an Agent query is a syntactically canonical ID: a single strict
/// atom whose `head:` is a known type code/prefix, or a stored node ID.
/// Returns the resolver outcome (conflicts propagate) when canonical.
fn agent_canonical_node<'a>(
    snapshot: &'a SnapshotView,
    raw: &str,
) -> Option<AppResult<Option<&'a Node>>> {
    let atoms = super::terms::tokenize_atoms(raw.trim());
    if atoms.len() != 1 {
        return None;
    }
    let atom = atoms[0].raw.as_str();
    let (head, suffix) = atom.split_once(':')?;
    if head.is_empty() || suffix.is_empty() {
        return None;
    }
    let known_head = crate::validate::TYPE_TO_CODE
        .iter()
        .any(|(_, code)| *code == head)
        || crate::validate::TYPE_TO_PREFIX
            .iter()
            .any(|(_, prefix)| *prefix == head);
    if !known_head && snapshot.node(atom).is_none() {
        return None;
    }
    Some(resolve_exact_id(snapshot, atom))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::NodeProperties;
    use crate::output::FindMode;

    fn node(id: &str, name: &str, description: &str) -> Node {
        Node {
            id: id.to_owned(),
            r#type: "Concept".to_owned(),
            name: name.to_owned(),
            properties: NodeProperties {
                description: description.to_owned(),
                ..Default::default()
            },
            source_files: Vec::new(),
        }
    }

    fn session_graph() -> GraphFile {
        let mut g = GraphFile::new("session-test");
        g.nodes = (0..8)
            .map(|i| {
                node(
                    &format!("concept:n{i}"),
                    &format!("Node {i} cache"),
                    "cache storage index behavior",
                )
            })
            .collect();
        g.edges = (0..7)
            .map(|i| crate::graph::Edge {
                source_id: format!("concept:n{i}"),
                target_id: format!("concept:n{}", i + 1),
                relation: "USES".to_owned(),
                properties: Default::default(),
            })
            .collect();
        g.notes = vec![Note {
            id: "note:n0".to_owned(),
            node_id: "concept:n0".to_owned(),
            body: "cache note".to_owned(),
            tags: vec!["cache".to_owned()],
            ..Default::default()
        }];
        g
    }

    fn options(mode: FindMode) -> SearchOptions {
        SearchOptions {
            mode,
            match_mode: MatchMode::Ranked,
            limit: 50,
            ..Default::default()
        }
    }

    fn request(text: &str, mode: FindMode) -> SearchRequest {
        SearchRequest {
            queries: vec![QuerySpec {
                text: text.to_owned(),
                offset: 0,
            }],
            options: options(mode),
        }
    }

    #[test]
    fn ten_sequential_searches_reuse_one_context_and_one_index_build() {
        let graph = session_graph();
        let mut session = SearchSession::from_graph(PathBuf::from("t.kg"), graph);
        // SnapshotView::build already built the shared FindContext once;
        // searches must not rebuild it. Verify via output context counter.
        crate::output::context_counter::take();
        index_counter::take();

        let queries = [
            "cache",
            "storage index",
            "node 3",
            "cache storage",
            "index behavior",
            "node 7",
            "missing-term-xyz",
            "USES cache",
            "concept:n2",
            "cache",
        ];
        let modes = [FindMode::Fuzzy, FindMode::Bm25, FindMode::Hybrid];
        for (i, query) in queries.iter().enumerate() {
            let mode = modes[i % modes.len()];
            let response = session.search(&request(query, mode)).expect("search");
            assert_eq!(response.pages.len(), 1);
        }

        // No new FindContext built during searches (snapshot's is reused).
        assert_eq!(
            crate::output::context_counter::take(),
            0,
            "searches must reuse the snapshot FindContext"
        );
        // BM25 index built at most once across all mode switches.
        assert_eq!(
            index_counter::take(),
            1,
            "BM25 index must be built exactly once per snapshot"
        );
    }

    #[test]
    fn mode_and_filter_changes_do_not_rebuild_index() {
        let graph = session_graph();
        let mut session = SearchSession::from_graph(PathBuf::from("t.kg"), graph);
        index_counter::take();

        let _ = session
            .search(&request("cache", FindMode::Bm25))
            .expect("bm25 search");
        let mut hybrid = request("cache", FindMode::Hybrid);
        hybrid.options.include_features = false;
        let _ = session.search(&hybrid).expect("hybrid search");
        let mut fuzzy = request("cache", FindMode::Fuzzy);
        fuzzy.options.include_metadata = true;
        let _ = session.search(&fuzzy).expect("fuzzy search");

        assert_eq!(
            index_counter::take(),
            1,
            "one index build across mode/filter changes"
        );
    }

    #[test]
    fn reload_with_same_count_external_edit_invalidates_snapshot() {
        let graph_a = session_graph();
        let mut session_a = SearchSession::from_graph(PathBuf::from("t.kg"), graph_a.clone());
        let snapshot_a = session_a.snapshot().id().clone();
        let page_a = session_a
            .search(&request("cache", FindMode::Bm25))
            .expect("search a")
            .pages
            .remove(0);
        assert!(page_a.total > 0);

        // Same node count, different content (external edit).
        let mut graph_b = graph_a.clone();
        for node in &mut graph_b.nodes {
            node.properties.description = "completely different zebra topic".to_owned();
        }
        let mut session_b = SearchSession::from_graph(PathBuf::from("t.kg"), graph_b);
        let snapshot_b = session_b.snapshot().id().clone();
        assert_ne!(
            snapshot_a.source_fingerprint, snapshot_b.source_fingerprint,
            "same-count edit must change the snapshot fingerprint"
        );

        index_counter::take();
        let page_b = session_b
            .search(&request("zebra", FindMode::Bm25))
            .expect("search b")
            .pages
            .remove(0);
        assert!(
            page_b.total > 0,
            "new snapshot must serve the edited content"
        );
        assert_eq!(
            index_counter::take(),
            1,
            "reloaded snapshot builds its own index once"
        );

        // Old session is immutable: still serves the original snapshot.
        let page_a2 = session_a
            .search(&request("cache", FindMode::Bm25))
            .expect("search a again")
            .pages
            .remove(0);
        assert_eq!(
            page_a.total, page_a2.total,
            "old snapshot results must not drift"
        );
    }

    #[test]
    fn search_does_not_mutate_primary_graph() {
        let graph = session_graph();
        let before = serde_json::to_vec(&graph).expect("serialize");
        let mut session = SearchSession::from_graph(PathBuf::from("t.kg"), graph.clone());
        let _ = session
            .search(&request("cache", FindMode::Bm25))
            .expect("search");
        let _ = session.browse(&options(FindMode::Bm25), 0).expect("browse");
        let after = serde_json::to_vec(session.snapshot().graph()).expect("serialize");
        assert_eq!(
            before, after,
            "search/browse must not mutate the snapshot graph"
        );
    }
}
