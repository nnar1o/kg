#![allow(
    clippy::too_many_arguments,
    clippy::needless_range_loop,
    clippy::manual_clamp,
    clippy::field_reassign_with_default
)]

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::annotate;
use crate::facts;
use crate::graph::{Edge, GraphFile, Node};
use crate::index::Bm25Index;
use crate::text_norm;

const DEFAULT_TARGET_CHARS: usize = 4200;
const MIN_TARGET_CHARS: usize = 300;
const MAX_TARGET_CHARS: usize = 12_000;
const FUZZY_NEIGHBOR_CONTEXT_CAP: u32 = 220;
const FUZZY_NO_PRIMARY_CONTEXT_DIVISOR: u32 = 3;
const FUZZY_NEIGHBOR_CONTEXT_DIVISOR: u32 = 3;
const FUZZY_DESCRIPTION_WEIGHT: u32 = 2;
const FUZZY_FACT_WEIGHT: u32 = 2;
const FUZZY_NOTE_BODY_WEIGHT: u32 = 1;
const FUZZY_NOTE_TAG_WEIGHT: u32 = 2;
const BM25_SELF_CONTEXT_WEIGHT: f64 = 3.0;
const BM25_NEIGHBOR_CONTEXT_WEIGHT: f64 = 1.0;
const FACT_VOLUME_BASE_CHARS: f64 = 500.0;
const FACT_VOLUME_MIN_FACTOR: f64 = 0.35;
const IMPORTANCE_NEUTRAL: f64 = 0.5;
const IMPORTANCE_MAX_ABS_BOOST: f64 = 66.0;
const SCORE_META_MAX_RATIO: f64 = 0.35;
const SCORE_META_MIN_CAP: i64 = 30;
const SCORE_META_MAX_CAP: i64 = 240;

#[derive(Debug, Clone, Copy)]
pub enum FindMode {
    Fuzzy,
    Bm25,
    Hybrid,
}

#[derive(Debug, Clone, Copy)]
pub struct FindTune {
    pub bm25: f64,
    pub fuzzy: f64,
    pub vector: f64,
}

impl FindTune {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut tune = Self::default();
        for part in raw.split(',') {
            let (key, value) = part.split_once('=')?;
            let value = value.trim().parse::<f64>().ok()?;
            match key.trim() {
                "bm25" => tune.bm25 = value,
                "fuzzy" => tune.fuzzy = value,
                "vector" => tune.vector = value,
                _ => return None,
            }
        }
        Some(tune.clamped())
    }

    fn clamped(self) -> Self {
        Self {
            bm25: self.bm25.clamp(0.0, 1.0),
            fuzzy: self.fuzzy.clamp(0.0, 1.0),
            vector: self.vector.clamp(0.0, 1.0),
        }
    }
}

impl Default for FindTune {
    fn default() -> Self {
        Self {
            bm25: 0.55,
            fuzzy: 0.35,
            vector: 0.10,
        }
    }
}

#[derive(Clone, Copy)]
struct ScoredNode<'a> {
    score: i64,
    node: &'a Node,
    breakdown: ScoreBreakdown,
}

impl ScoredNode<'_> {
    fn into_result(self) -> ScoredNodeResult {
        ScoredNodeResult {
            score: self.score,
            node: self.node.clone(),
            breakdown: ScoreBreakdownResult {
                raw_relevance: self.breakdown.raw_relevance,
                normalized_relevance: self.breakdown.normalized_relevance,
                lexical_boost: self.breakdown.lexical_boost,
                importance_boost: self.breakdown.importance_boost,
                authority_raw: self.breakdown.authority_raw,
                authority_applied: self.breakdown.authority_applied,
                authority_cap: self.breakdown.authority_cap,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ScoreBreakdown {
    raw_relevance: f64,
    normalized_relevance: i64,
    lexical_boost: i64,
    importance_boost: i64,
    authority_raw: i64,
    authority_applied: i64,
    authority_cap: i64,
}

struct RawCandidate<'a> {
    node: &'a Node,
    raw_relevance: f64,
    lexical_boost: i64,
}

/// Snapshot-scoped lookup structure for find evaluation and rendering.
///
/// Built once per loaded graph snapshot and shared by every query of a
/// multi-query request (and by one search session). Stores owned graph
/// indices only — no borrows of the graph — so a session can own the graph
/// and its context side by side without a self-referential struct. All
/// lists preserve graph order; neighbor lists are sorted by node id and
/// deduplicated by id, exactly like the previous per-query context.
#[derive(Debug)]
pub struct FindContext {
    /// Node id -> first node index with that id (matches `GraphFile::node_by_id`).
    node_index: HashMap<String, usize>,
    /// Node index -> note indices into `graph.notes`, in graph order.
    notes_by_node: Vec<Vec<usize>>,
    /// Node index -> neighbor node indices, sorted by id, deduped by id.
    neighbors_by_node: Vec<Vec<usize>>,
    /// Node index -> incident edge indices (both directions), graph order.
    /// A self-loop edge appears once.
    incident_edges: Vec<Vec<usize>>,
    /// Node index -> outgoing edge indices, graph order.
    outgoing_edges: Vec<Vec<usize>>,
    /// Node index -> incoming edge indices, graph order.
    incoming_edges: Vec<Vec<usize>>,
    /// Per-node fact-volume normalizer, precomputed at build.
    fact_volume: Vec<f64>,
}

impl FindContext {
    /// Build the lookup structure for one graph snapshot.
    pub fn build(graph: &GraphFile) -> Self {
        #[cfg(test)]
        context_counter::record();

        let node_count = graph.nodes.len();
        let mut node_index: HashMap<String, usize> = HashMap::with_capacity(node_count);
        for (idx, node) in graph.nodes.iter().enumerate() {
            // First occurrence wins so lookups match `node_by_id`.
            node_index.entry(node.id.clone()).or_insert(idx);
        }

        let mut notes_by_node = vec![Vec::new(); node_count];
        for (idx, note) in graph.notes.iter().enumerate() {
            if let Some(&node_idx) = node_index.get(&note.node_id) {
                notes_by_node[node_idx].push(idx);
            }
        }

        let mut neighbors_by_node = vec![Vec::new(); node_count];
        let mut incident_edges = vec![Vec::new(); node_count];
        let mut outgoing_edges = vec![Vec::new(); node_count];
        let mut incoming_edges = vec![Vec::new(); node_count];
        for (idx, edge) in graph.edges.iter().enumerate() {
            let source_idx = node_index.get(&edge.source_id).copied();
            let target_idx = node_index.get(&edge.target_id).copied();
            if let Some(source_idx) = source_idx {
                outgoing_edges[source_idx].push(idx);
                incident_edges[source_idx].push(idx);
            }
            if let Some(target_idx) = target_idx {
                incoming_edges[target_idx].push(idx);
                if Some(target_idx) != source_idx {
                    incident_edges[target_idx].push(idx);
                }
            }
            if let (Some(source_idx), Some(target_idx)) = (source_idx, target_idx) {
                neighbors_by_node[source_idx].push(target_idx);
                neighbors_by_node[target_idx].push(source_idx);
            }
        }

        for neighbors in &mut neighbors_by_node {
            neighbors.sort_by(|&left, &right| graph.nodes[left].id.cmp(&graph.nodes[right].id));
            neighbors.dedup_by(|left, right| graph.nodes[*left].id == graph.nodes[*right].id);
        }

        let fact_volume = graph.nodes.iter().map(fact_volume_normalizer).collect();

        Self {
            node_index,
            notes_by_node,
            neighbors_by_node,
            incident_edges,
            outgoing_edges,
            incoming_edges,
            fact_volume,
        }
    }

    /// First node index with this id, if the snapshot contains it.
    pub fn node_index(&self, node_id: &str) -> Option<usize> {
        self.node_index.get(node_id).copied()
    }

    /// Note indices attached to a node, in graph order.
    pub fn note_indices(&self, node_idx: usize) -> &[usize] {
        self.notes_by_node
            .get(node_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Neighbor node indices: sorted by neighbor id, deduplicated by id.
    pub fn neighbor_indices(&self, node_idx: usize) -> &[usize] {
        self.neighbors_by_node
            .get(node_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Incident edge indices (outgoing and incoming), in graph order.
    pub fn incident_edge_indices(&self, node_idx: usize) -> &[usize] {
        self.incident_edges
            .get(node_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Outgoing edge indices for a node, in graph order.
    pub fn outgoing_edge_indices(&self, node_idx: usize) -> &[usize] {
        self.outgoing_edges
            .get(node_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Incoming edge indices for a node, in graph order.
    pub fn incoming_edge_indices(&self, node_idx: usize) -> &[usize] {
        self.incoming_edges
            .get(node_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Precomputed fact-volume normalizer for a node.
    pub fn fact_volume(&self, node_idx: usize) -> f64 {
        self.fact_volume.get(node_idx).copied().unwrap_or(1.0)
    }
}

#[derive(Debug, Clone, ::serde::Serialize)]
pub struct ScoreBreakdownResult {
    pub raw_relevance: f64,
    pub normalized_relevance: i64,
    pub lexical_boost: i64,
    pub importance_boost: i64,
    pub authority_raw: i64,
    pub authority_applied: i64,
    pub authority_cap: i64,
}

#[derive(Debug, Clone)]
pub struct ScoredNodeResult {
    pub score: i64,
    pub node: Node,
    pub breakdown: ScoreBreakdownResult,
}

/// One evaluated query: every matching row counted once, truncated to the limit.
///
/// Renderers, access diagnostics and JSON output all consume the same
/// evaluation, so a query is never scored twice for one request.
#[derive(Debug, Clone)]
pub struct FindEvaluation {
    pub query: String,
    /// Total matches before the limit was applied.
    pub total: usize,
    /// Ranked rows actually shown, ordered by score then canonical node id.
    pub rows: Vec<ScoredNodeResult>,
}

/// Evaluate one find query exactly once.
///
/// Builds a fresh snapshot context; multi-query callers should prefer
/// [`evaluate_find_with_context`] with one shared context.
pub fn evaluate_find(
    graph: &GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> FindEvaluation {
    let context = FindContext::build(graph);
    evaluate_find_with_context(
        graph,
        &context,
        query,
        limit,
        include_features,
        include_metadata,
        mode,
        index,
        tune,
    )
}

/// Evaluate one find query against a shared snapshot context.
pub(crate) fn evaluate_find_with_context(
    graph: &GraphFile,
    context: &FindContext,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> FindEvaluation {
    let matches = find_all_matches_with_index(
        graph,
        context,
        query,
        include_features,
        include_metadata,
        mode,
        index,
        tune,
    );
    let total = matches.len();
    let rows = matches
        .into_iter()
        .take(limit)
        .map(|scored| scored.into_result())
        .collect();
    #[cfg(test)]
    evaluation_counter::record();
    FindEvaluation {
        query: query.to_owned(),
        total,
        rows,
    }
}

#[cfg(test)]
pub(crate) mod evaluation_counter {
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn record() {
        COUNT.with(|count| count.set(count.get() + 1));
    }

    /// Number of queries evaluated on this thread since the last reset.
    pub(crate) fn take() -> usize {
        COUNT.with(|count| count.replace(0))
    }
}

#[cfg(test)]
pub(crate) mod context_counter {
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn record() {
        COUNT.with(|count| count.set(count.get() + 1));
    }

    /// Number of find contexts built on this thread since the last reset.
    pub(crate) fn take() -> usize {
        COUNT.with(|count| count.replace(0))
    }
}

pub fn render_find(
    graph: &GraphFile,
    queries: &[String],
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    full: bool,
) -> String {
    render_find_with_index(
        graph,
        queries,
        limit,
        include_features,
        include_metadata,
        mode,
        full,
        false,
        None,
    )
}

pub fn render_find_with_index(
    graph: &GraphFile,
    queries: &[String],
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    full: bool,
    debug_score: bool,
    index: Option<&Bm25Index>,
) -> String {
    render_find_with_index_tuned(
        graph,
        queries,
        limit,
        include_features,
        include_metadata,
        mode,
        full,
        debug_score,
        index,
        None,
    )
}

pub fn render_find_with_index_tuned(
    graph: &GraphFile,
    queries: &[String],
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    full: bool,
    debug_score: bool,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> String {
    let context = FindContext::build(graph);
    let evaluations: Vec<FindEvaluation> = queries
        .iter()
        .map(|query| {
            evaluate_find_with_context(
                graph,
                &context,
                query,
                limit,
                include_features,
                include_metadata,
                mode,
                index,
                tune,
            )
        })
        .collect();
    render_find_evaluations_ctx(graph, &evaluations, full, debug_score, &context)
}

/// Render evaluated queries as text; exact and full output share one evaluation.
pub fn render_find_evaluations(
    graph: &GraphFile,
    evaluations: &[FindEvaluation],
    full: bool,
    debug_score: bool,
) -> String {
    let ctx = FindContext::build(graph);
    render_find_evaluations_ctx(graph, evaluations, full, debug_score, &ctx)
}

/// Render evaluated queries using a pre-built snapshot context (no graph rescans).
pub fn render_find_evaluations_ctx(
    graph: &GraphFile,
    evaluations: &[FindEvaluation],
    full: bool,
    debug_score: bool,
    ctx: &FindContext,
) -> String {
    let mut sections = Vec::new();
    for evaluation in evaluations {
        let shown = evaluation.rows.len();
        let mut lines = vec![render_result_header(
            &evaluation.query,
            shown,
            evaluation.total,
        )];
        for scored in &evaluation.rows {
            lines.push(render_scored_node_block_ctx(
                graph,
                scored,
                full,
                debug_score,
                Some(evaluation.query.as_str()),
                ctx,
            ));
        }
        push_limit_omission_line(&mut lines, shown, evaluation.total);
        sections.push(lines.join("\n"));
    }
    format!("{}\n", sections.join("\n\n"))
}

pub fn find_nodes(
    graph: &GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
) -> Vec<Node> {
    find_matches_with_index(
        graph,
        query,
        limit,
        include_features,
        include_metadata,
        mode,
        None,
        None,
    )
    .into_iter()
    .map(|item| item.node.clone())
    .collect()
}

pub fn find_nodes_with_index(
    graph: &GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
) -> Vec<Node> {
    find_matches_with_index(
        graph,
        query,
        limit,
        include_features,
        include_metadata,
        mode,
        index,
        None,
    )
    .into_iter()
    .map(|item| item.node.clone())
    .collect()
}

pub fn find_nodes_with_index_tuned(
    graph: &GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> Vec<Node> {
    find_matches_with_index(
        graph,
        query,
        limit,
        include_features,
        include_metadata,
        mode,
        index,
        tune,
    )
    .into_iter()
    .map(|item| item.node.clone())
    .collect()
}

pub fn find_nodes_and_total_with_index(
    graph: &GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
) -> (usize, Vec<Node>) {
    let context = FindContext::build(graph);
    let matches = find_all_matches_with_index(
        graph,
        &context,
        query,
        include_features,
        include_metadata,
        mode,
        index,
        None,
    );
    let total = matches.len();
    let nodes = matches
        .into_iter()
        .take(limit)
        .map(|item| item.node.clone())
        .collect();
    (total, nodes)
}

pub fn find_scored_nodes_and_total_with_index(
    graph: &GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
) -> (usize, Vec<ScoredNodeResult>) {
    find_scored_nodes_and_total_with_index_tuned(
        graph,
        query,
        limit,
        include_features,
        include_metadata,
        mode,
        index,
        None,
    )
}

pub fn find_scored_nodes_and_total_with_index_tuned(
    graph: &GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> (usize, Vec<ScoredNodeResult>) {
    let context = FindContext::build(graph);
    let matches = find_all_matches_with_index(
        graph,
        &context,
        query,
        include_features,
        include_metadata,
        mode,
        index,
        tune,
    );
    let total = matches.len();
    let nodes = matches
        .into_iter()
        .take(limit)
        .map(|item| ScoredNodeResult {
            score: item.score,
            node: item.node.clone(),
            breakdown: ScoreBreakdownResult {
                raw_relevance: item.breakdown.raw_relevance,
                normalized_relevance: item.breakdown.normalized_relevance,
                lexical_boost: item.breakdown.lexical_boost,
                importance_boost: item.breakdown.importance_boost,
                authority_raw: item.breakdown.authority_raw,
                authority_applied: item.breakdown.authority_applied,
                authority_cap: item.breakdown.authority_cap,
            },
        })
        .collect();
    (total, nodes)
}

pub fn count_find_results(
    graph: &GraphFile,
    queries: &[String],
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
) -> usize {
    count_find_results_with_index(
        graph,
        queries,
        limit,
        include_features,
        include_metadata,
        mode,
        None,
    )
}

pub fn count_find_results_with_index(
    graph: &GraphFile,
    queries: &[String],
    _limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
) -> usize {
    let context = FindContext::build(graph);
    let mut total = 0;
    for query in queries {
        total += find_all_matches_with_index(
            graph,
            &context,
            query,
            include_features,
            include_metadata,
            mode,
            index,
            None,
        )
        .len();
    }
    total
}

pub fn render_node(graph: &GraphFile, node: &Node, full: bool) -> String {
    let ctx = FindContext::build(graph);
    format!(
        "{}\n",
        render_node_block_with_query_ctx(graph, node, full, None, &ctx)
    )
}

pub fn render_node_adaptive(graph: &GraphFile, node: &Node, target_chars: Option<usize>) -> String {
    let target = clamp_target_chars(target_chars);
    let ctx = FindContext::build(graph);
    let mut candidates = Vec::new();
    for (depth, detail, edge_cap) in [
        (0usize, DetailLevel::Rich, 8usize),
        (1usize, DetailLevel::Rich, 8usize),
        (2usize, DetailLevel::Rich, 6usize),
        (2usize, DetailLevel::Compact, 6usize),
        (2usize, DetailLevel::Minimal, 2usize),
    ] {
        let rendered = render_single_node_candidate_ctx(graph, node, depth, detail, edge_cap, &ctx);
        candidates.push(Candidate {
            rendered,
            depth,
            detail,
            shown_nodes: 1 + depth,
        });
    }
    pick_best_candidate(candidates, target)
}

pub fn render_find_adaptive_with_index(
    graph: &GraphFile,
    queries: &[String],
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    target_chars: Option<usize>,
    debug_score: bool,
    index: Option<&Bm25Index>,
) -> String {
    render_find_adaptive_with_index_tuned(
        graph,
        queries,
        limit,
        include_features,
        include_metadata,
        mode,
        target_chars,
        debug_score,
        index,
        None,
    )
}

pub fn render_find_adaptive_with_index_tuned(
    graph: &GraphFile,
    queries: &[String],
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    target_chars: Option<usize>,
    debug_score: bool,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> String {
    let context = FindContext::build(graph);
    let evaluations: Vec<FindEvaluation> = queries
        .iter()
        .map(|query| {
            evaluate_find_with_context(
                graph,
                &context,
                query,
                limit,
                include_features,
                include_metadata,
                mode,
                index,
                tune,
            )
        })
        .collect();
    render_find_adaptive_evaluations_ctx(graph, &evaluations, target_chars, debug_score, &context)
}

/// Render evaluated queries with adaptive detail, reusing one evaluation per query.
pub fn render_find_adaptive_evaluations(
    graph: &GraphFile,
    evaluations: &[FindEvaluation],
    target_chars: Option<usize>,
    debug_score: bool,
) -> String {
    let ctx = FindContext::build(graph);
    render_find_adaptive_evaluations_ctx(graph, evaluations, target_chars, debug_score, &ctx)
}

/// Render evaluated queries with adaptive detail using a pre-built context.
pub fn render_find_adaptive_evaluations_ctx(
    graph: &GraphFile,
    evaluations: &[FindEvaluation],
    target_chars: Option<usize>,
    debug_score: bool,
    ctx: &FindContext,
) -> String {
    let target = clamp_target_chars(target_chars);
    let mut sections = Vec::new();
    for evaluation in evaluations {
        let section = if evaluation.rows.len() == 1 {
            render_single_result_section_ctx(
                graph,
                &evaluation.query,
                &evaluation.rows[0],
                evaluation.total,
                target,
                debug_score,
                ctx,
            )
        } else {
            render_multi_result_section_ctx(
                graph,
                &evaluation.query,
                &evaluation.rows,
                evaluation.total,
                target,
                debug_score,
                ctx,
            )
        };
        sections.push(section);
    }
    format!("{}\n", sections.join("\n\n"))
}

pub fn render_annotate(graph: &GraphFile, text: &str) -> String {
    render_annotate_with_index(graph, text, None)
}

pub fn render_annotate_with_index(
    graph: &GraphFile,
    text: &str,
    index: Option<&Bm25Index>,
) -> String {
    let selected = annotate::collect_annotations(graph, text, index);
    format!(
        "{}\n",
        annotate::render_annotated_text_with_graph(text, &selected, &graph_id(graph))
    )
}

fn graph_id(graph: &GraphFile) -> String {
    graph
        .node_by_id("^:graph_info")
        .and_then(|node| {
            node.properties
                .key_facts
                .iter()
                .find_map(|fact| fact.strip_prefix("graph_uuid="))
        })
        .map(str::to_owned)
        .unwrap_or_else(|| graph.metadata.name.clone())
}

pub fn render_facts(graph: &GraphFile, text: &str, limit: usize, json: bool) -> String {
    render_facts_with_index(graph, text, limit, json, None)
}

pub fn render_facts_with_index(
    graph: &GraphFile,
    text: &str,
    limit: usize,
    json: bool,
    index: Option<&Bm25Index>,
) -> String {
    let matches = facts::collect_facts(graph, text, limit, index);
    if json {
        return serde_json::to_string_pretty(&matches).unwrap_or_else(|_| "[]".to_owned());
    }

    let rendered = matches
        .into_iter()
        .map(|item| format!("{}: {}", item.node_id, item.fact))
        .collect::<Vec<_>>()
        .join("\n");
    if rendered.is_empty() {
        String::new()
    } else {
        format!("{rendered}\n")
    }
}

#[derive(Clone, Copy)]
enum DetailLevel {
    Rich,
    Compact,
    Minimal,
}

struct Candidate {
    rendered: String,
    depth: usize,
    detail: DetailLevel,
    shown_nodes: usize,
}

impl DetailLevel {
    fn utility_bonus(self) -> usize {
        match self {
            DetailLevel::Rich => 20,
            DetailLevel::Compact => 10,
            DetailLevel::Minimal => 0,
        }
    }
}

fn clamp_target_chars(target_chars: Option<usize>) -> usize {
    target_chars
        .unwrap_or(DEFAULT_TARGET_CHARS)
        .clamp(MIN_TARGET_CHARS, MAX_TARGET_CHARS)
}

#[allow(dead_code)]
fn render_single_result_section(
    graph: &GraphFile,
    query: &str,
    node: &ScoredNodeResult,
    total_available: usize,
    target: usize,
    debug_score: bool,
) -> String {
    let ctx = FindContext::build(graph);
    render_single_result_section_ctx(
        graph,
        query,
        node,
        total_available,
        target,
        debug_score,
        &ctx,
    )
}

fn render_single_result_section_ctx(
    graph: &GraphFile,
    query: &str,
    node: &ScoredNodeResult,
    total_available: usize,
    target: usize,
    debug_score: bool,
    ctx: &FindContext,
) -> String {
    let header = render_result_header(query, 1, total_available);
    let mut candidates = Vec::new();
    for (depth, detail, edge_cap) in [
        (0usize, DetailLevel::Rich, 8usize),
        (1usize, DetailLevel::Rich, 8usize),
        (2usize, DetailLevel::Rich, 6usize),
        (2usize, DetailLevel::Compact, 6usize),
        (2usize, DetailLevel::Minimal, 2usize),
    ] {
        candidates.push(Candidate {
            rendered: render_single_result_candidate_ctx(
                graph,
                query,
                &header,
                node,
                total_available,
                depth,
                detail,
                edge_cap,
                false,
                debug_score,
                ctx,
            ),
            depth,
            detail,
            shown_nodes: 1 + depth,
        });
    }
    pick_best_candidate(candidates, target)
        .trim_end()
        .to_owned()
}

#[allow(dead_code)]
fn render_multi_result_section(
    graph: &GraphFile,
    query: &str,
    nodes: &[ScoredNodeResult],
    total_available: usize,
    target: usize,
    debug_score: bool,
) -> String {
    let ctx = FindContext::build(graph);
    render_multi_result_section_ctx(
        graph,
        query,
        nodes,
        total_available,
        target,
        debug_score,
        &ctx,
    )
}

fn render_multi_result_section_ctx(
    graph: &GraphFile,
    query: &str,
    nodes: &[ScoredNodeResult],
    total_available: usize,
    target: usize,
    debug_score: bool,
    ctx: &FindContext,
) -> String {
    let visible_total = nodes.len();
    let mut candidates = Vec::new();
    let full_cap = visible_total;
    let mid_cap = full_cap.min(5);
    let low_cap = full_cap.min(3);

    for (detail, edge_cap, result_cap, depth) in [
        (DetailLevel::Rich, 4usize, full_cap.min(4), 0usize),
        (DetailLevel::Compact, 3usize, full_cap, 0usize),
        (DetailLevel::Rich, 2usize, mid_cap, 1usize),
        (DetailLevel::Compact, 1usize, full_cap, 0usize),
        (DetailLevel::Minimal, 1usize, mid_cap, 0usize),
        (DetailLevel::Minimal, 0usize, low_cap, 0usize),
        (DetailLevel::Minimal, 0usize, low_cap.min(2), 1usize),
    ] {
        let shown = result_cap.min(nodes.len());
        let mut lines = vec![render_result_header(query, shown, total_available)];
        for node in nodes.iter().take(shown) {
            lines.extend(render_scored_node_candidate_lines_ctx(
                graph,
                query,
                node,
                0,
                detail,
                edge_cap,
                debug_score,
                ctx,
            ));
            if depth > 0 {
                lines.extend(render_neighbor_layers_ctx(
                    graph, &node.node, depth, detail, ctx,
                ));
            }
        }
        if visible_total > shown {
            lines.push(format!("... +{} more nodes omitted", visible_total - shown));
        }
        push_limit_omission_line(&mut lines, visible_total, total_available);
        candidates.push(Candidate {
            rendered: format!("{}\n", lines.join("\n")),
            depth,
            detail,
            shown_nodes: shown,
        });
    }

    pick_best_candidate(candidates, target)
        .trim_end()
        .to_owned()
}

fn pick_best_candidate(candidates: Vec<Candidate>, target: usize) -> String {
    let lower = (target as f64 * 0.7) as usize;
    let mut best: Option<(usize, usize, usize, usize, String)> = None;

    for candidate in candidates {
        let chars = candidate.rendered.chars().count();
        let overshoot = chars.saturating_sub(target);
        let undershoot = lower.saturating_sub(chars);
        let penalty = overshoot.saturating_mul(10).saturating_add(undershoot);
        let utility = candidate
            .depth
            .saturating_mul(100)
            .saturating_add(candidate.shown_nodes.saturating_mul(5))
            .saturating_add(candidate.detail.utility_bonus());

        let entry = (
            penalty,
            overshoot,
            usize::MAX - utility,
            usize::MAX - chars,
            candidate.rendered,
        );
        if best.as_ref().is_none_or(|current| {
            entry.0 < current.0
                || (entry.0 == current.0 && entry.1 < current.1)
                || (entry.0 == current.0 && entry.1 == current.1 && entry.2 < current.2)
                || (entry.0 == current.0
                    && entry.1 == current.1
                    && entry.2 == current.2
                    && entry.3 < current.3)
        }) {
            best = Some(entry);
        }
    }

    best.map(|item| item.4).unwrap_or_else(|| "\n".to_owned())
}

fn render_result_header(query: &str, shown: usize, total: usize) -> String {
    let query = escape_cli_text(query);
    if shown < total {
        format!("? {query} ({shown}/{total})")
    } else {
        format!("? {query} ({total})")
    }
}

fn push_limit_omission_line(lines: &mut Vec<String>, shown: usize, total: usize) {
    let omitted = total.saturating_sub(shown);
    if omitted > 0 {
        lines.push(format!("... {omitted} more nodes omitted by limit"));
    }
}

#[allow(dead_code)]
fn render_single_node_candidate(
    graph: &GraphFile,
    node: &Node,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
) -> String {
    let ctx = FindContext::build(graph);
    render_single_node_candidate_ctx(graph, node, depth, detail, edge_cap, &ctx)
}

fn render_single_node_candidate_ctx(
    graph: &GraphFile,
    node: &Node,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
    ctx: &FindContext,
) -> String {
    let lines =
        render_single_node_candidate_lines_ctx(graph, node, depth, detail, edge_cap, None, ctx);
    format!("{}\n", lines.join("\n"))
}

#[allow(dead_code)]
fn render_single_result_candidate(
    graph: &GraphFile,
    query: &str,
    header: &str,
    node: &ScoredNodeResult,
    total_available: usize,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
    full: bool,
    debug_score: bool,
) -> String {
    let ctx = FindContext::build(graph);
    render_single_result_candidate_ctx(
        graph,
        query,
        header,
        node,
        total_available,
        depth,
        detail,
        edge_cap,
        full,
        debug_score,
        &ctx,
    )
}

fn render_single_result_candidate_ctx(
    graph: &GraphFile,
    query: &str,
    header: &str,
    node: &ScoredNodeResult,
    total_available: usize,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
    full: bool,
    debug_score: bool,
    ctx: &FindContext,
) -> String {
    let mut lines = vec![header.to_owned()];
    if full {
        lines.push(render_scored_node_block_ctx(
            graph,
            node,
            true,
            debug_score,
            Some(query),
            ctx,
        ));
    } else {
        lines.extend(render_scored_node_candidate_lines_ctx(
            graph,
            query,
            node,
            depth,
            detail,
            edge_cap,
            debug_score,
            ctx,
        ));
    }
    push_limit_omission_line(&mut lines, 1, total_available);
    format!("{}\n", lines.join("\n"))
}

#[allow(dead_code)]
fn render_single_node_candidate_lines(
    graph: &GraphFile,
    node: &Node,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
    query: Option<&str>,
) -> Vec<String> {
    let ctx = FindContext::build(graph);
    render_single_node_candidate_lines_ctx(graph, node, depth, detail, edge_cap, query, &ctx)
}

fn render_single_node_candidate_lines_ctx(
    graph: &GraphFile,
    node: &Node,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
    query: Option<&str>,
    ctx: &FindContext,
) -> Vec<String> {
    let mut lines = render_node_lines_with_edges_ctx(graph, node, detail, edge_cap, query, ctx);
    if depth > 0 {
        lines.extend(render_neighbor_layers_ctx(graph, node, depth, detail, ctx));
    }
    lines
}

#[allow(dead_code)]
fn render_scored_node_candidate_lines(
    graph: &GraphFile,
    query: &str,
    node: &ScoredNodeResult,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
    debug_score: bool,
) -> Vec<String> {
    let ctx = FindContext::build(graph);
    render_scored_node_candidate_lines_ctx(
        graph,
        query,
        node,
        depth,
        detail,
        edge_cap,
        debug_score,
        &ctx,
    )
}

fn render_scored_node_candidate_lines_ctx(
    graph: &GraphFile,
    query: &str,
    node: &ScoredNodeResult,
    depth: usize,
    detail: DetailLevel,
    edge_cap: usize,
    debug_score: bool,
    ctx: &FindContext,
) -> Vec<String> {
    let mut lines = vec![format!("score: {}", node.score)];
    if debug_score {
        lines.push(render_score_debug_line(node));
    }
    lines.extend(render_single_node_candidate_lines_ctx(
        graph,
        &node.node,
        depth,
        detail,
        edge_cap,
        Some(query),
        ctx,
    ));
    lines
}

fn render_scored_node_block_ctx(
    graph: &GraphFile,
    node: &ScoredNodeResult,
    full: bool,
    debug_score: bool,
    query: Option<&str>,
    ctx: &FindContext,
) -> String {
    if debug_score {
        format!(
            "score: {}\n{}\n{}",
            node.score,
            render_score_debug_line(node),
            render_node_block_with_query_ctx(graph, &node.node, full, query, ctx)
        )
    } else {
        format!(
            "score: {}\n{}",
            node.score,
            render_node_block_with_query_ctx(graph, &node.node, full, query, ctx)
        )
    }
}

#[allow(dead_code)]
fn render_scored_node_block(
    graph: &GraphFile,
    node: &ScoredNodeResult,
    full: bool,
    debug_score: bool,
    query: Option<&str>,
) -> String {
    let ctx = FindContext::build(graph);
    render_scored_node_block_ctx(graph, node, full, debug_score, query, &ctx)
}

fn render_score_debug_line(node: &ScoredNodeResult) -> String {
    format!(
        "score_debug: raw_relevance={:.3} normalized_relevance={} lexical_boost={} importance_boost={} authority_raw={} authority_applied={} authority_cap={}",
        node.breakdown.raw_relevance,
        node.breakdown.normalized_relevance,
        node.breakdown.lexical_boost,
        node.breakdown.importance_boost,
        node.breakdown.authority_raw,
        node.breakdown.authority_applied,
        node.breakdown.authority_cap,
    )
}

#[allow(dead_code)]
fn render_neighbor_layers(
    graph: &GraphFile,
    root: &Node,
    max_depth: usize,
    detail: DetailLevel,
) -> Vec<String> {
    // Legacy wrapper: build a one-shot context (hot paths use _ctx with a shared one).
    let ctx = FindContext::build(graph);
    render_neighbor_layers_ctx(graph, root, max_depth, detail, &ctx)
}

fn render_neighbor_layers_ctx(
    graph: &GraphFile,
    root: &Node,
    max_depth: usize,
    detail: DetailLevel,
    ctx: &FindContext,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([root.id.clone()]);
    let mut queue: VecDeque<(String, usize)> = VecDeque::from([(root.id.clone(), 0usize)]);
    let mut layers: Vec<Vec<&Node>> = vec![Vec::new(); max_depth + 1];

    while let Some((node_id, depth)) = queue.pop_front() {
        if depth >= max_depth {
            continue;
        }
        for incident in incident_edges_ctx(graph, &node_id, ctx) {
            if seen.insert(incident.related.id.clone()) {
                let next_depth = depth + 1;
                if next_depth <= max_depth {
                    layers[next_depth].push(incident.related);
                    queue.push_back((incident.related.id.clone(), next_depth));
                }
            }
        }
    }

    for depth in 1..=max_depth {
        if layers[depth].is_empty() {
            continue;
        }
        let cap = match detail {
            DetailLevel::Rich => 6,
            DetailLevel::Compact => 4,
            DetailLevel::Minimal => 3,
        };
        let shown = layers[depth].len().min(cap);
        out.push(format!(
            "depth {depth}: {shown}/{} neighbors",
            layers[depth].len()
        ));
        for node in layers[depth].iter().take(shown) {
            out.extend(render_node_identity_lines(node, detail));
        }
        if layers[depth].len() > shown {
            out.push(format!(
                "... +{} more neighbors omitted",
                layers[depth].len() - shown
            ));
        }
    }

    out
}

#[allow(dead_code)]
fn render_node_lines_with_edges(
    graph: &GraphFile,
    node: &Node,
    detail: DetailLevel,
    edge_cap: usize,
    query: Option<&str>,
) -> Vec<String> {
    let ctx = FindContext::build(graph);
    render_node_lines_with_edges_ctx(graph, node, detail, edge_cap, query, &ctx)
}

fn render_node_lines_with_edges_ctx(
    graph: &GraphFile,
    node: &Node,
    detail: DetailLevel,
    edge_cap: usize,
    query: Option<&str>,
    ctx: &FindContext,
) -> Vec<String> {
    let mut lines = render_node_identity_lines(node, detail);
    lines.extend(render_node_link_lines_ctx(
        graph, node, edge_cap, query, ctx,
    ));
    lines
}

fn render_node_identity_lines(node: &Node, detail: DetailLevel) -> Vec<String> {
    let mut lines = Vec::new();
    let display_name = node_display_name(node);
    match detail {
        DetailLevel::Rich => {
            lines.push(format!(
                "# {} | {} [{}]",
                node.id,
                escape_cli_text(&display_name),
                node.r#type
            ));
            if !node.properties.alias.is_empty() {
                lines.push(format!(
                    "aka: {}",
                    node.properties
                        .alias
                        .iter()
                        .map(|alias| escape_cli_text(alias))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            push_description_line(
                &mut lines,
                &node.properties.description,
                None,
                Some(&display_name),
            );
            let shown_facts = node.properties.key_facts.len().min(3);
            for fact in node.properties.key_facts.iter().take(shown_facts) {
                lines.push(format!("- {}", escape_cli_text(fact)));
            }
            let omitted = node.properties.key_facts.len().saturating_sub(shown_facts);
            if omitted > 0 {
                lines.push(format!("... {omitted} more facts omitted"));
            }
        }
        DetailLevel::Compact => {
            lines.push(format!(
                "# {} | {} [{}]",
                node.id,
                escape_cli_text(&display_name),
                node.r#type
            ));
            push_description_line(
                &mut lines,
                &node.properties.description,
                Some(140),
                Some(&display_name),
            );
            if let Some(fact) = node.properties.key_facts.first() {
                lines.push(format!("- {}", escape_cli_text(fact)));
            }
        }
        DetailLevel::Minimal => {
            lines.push(format!(
                "# {} | {} [{}]",
                node.id,
                escape_cli_text(&display_name),
                node.r#type
            ));
        }
    }
    lines
}

fn node_display_name(node: &Node) -> String {
    if !node.name.trim().is_empty() {
        return node.name.clone();
    }
    let raw = node
        .id
        .split_once(':')
        .map(|(_, suffix)| {
            suffix
                .rsplit_once(':')
                .map(|(name, _)| name)
                .unwrap_or(suffix)
        })
        .unwrap_or(node.id.as_str())
        .to_owned();
    unescape_generated_name(&raw)
}

fn unescape_generated_name(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '~' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('~') => out.push('~'),
            Some('c') => out.push(':'),
            Some(other) => {
                out.push('~');
                out.push(other);
            }
            None => out.push('~'),
        }
    }
    out
}

fn render_node_link_lines_ctx(
    graph: &GraphFile,
    node: &Node,
    edge_cap: usize,
    query: Option<&str>,
    ctx: &FindContext,
) -> Vec<String> {
    let mut incident = incident_edges_ctx(graph, &node.id, ctx);
    if let Some(query) = query {
        let query_terms = text_norm::expand_query_terms(query);
        if !query_terms.is_empty() {
            incident.sort_by(|left, right| {
                let right_relevance = incident_edge_query_relevance(right, &query_terms);
                let left_relevance = incident_edge_query_relevance(left, &query_terms);
                right_relevance
                    .cmp(&left_relevance)
                    .then_with(|| incident_edge_default_cmp(left, right))
            });
        }
    }
    if incident.is_empty() {
        return Vec::new();
    }

    let mut lines = Vec::new();
    if incident.len() > 12 {
        lines.push(format!("links: {} total", incident.len()));
        let (out_summary, in_summary) = summarize_relations(&incident);
        if !out_summary.is_empty() {
            lines.push(format!("out: {out_summary}"));
        }
        if !in_summary.is_empty() {
            lines.push(format!("in: {in_summary}"));
        }
    }

    let shown = incident.len().min(edge_cap);
    let total_incident = incident.len();
    for edge in incident.into_iter().take(shown) {
        let prefix = if edge.incoming { "<-" } else { "->" };
        lines.extend(render_edge_lines(prefix, edge.edge, edge.related, false));
    }
    if edge_cap > 0 && total_incident > shown {
        lines.push(format!("... {} more links omitted", total_incident - shown));
    }
    lines
}

#[allow(dead_code)]
fn render_node_link_lines(
    graph: &GraphFile,
    node: &Node,
    edge_cap: usize,
    query: Option<&str>,
) -> Vec<String> {
    // Build a temporary context only when needed - normally callers provide one
    let ctx = FindContext::build(graph);
    render_node_link_lines_ctx(graph, node, edge_cap, query, &ctx)
}

/// Legacy incident-count via full graph scan. Fast path uses
/// `ctx.incident_edge_indices(...).len()` in render; this remains for tests
/// and as a documented fallback reference.
#[allow(dead_code)]
fn incident_count(graph: &GraphFile, node_id: &str) -> usize {
    graph
        .edges
        .iter()
        .filter(|edge| edge.source_id == node_id || edge.target_id == node_id)
        .count()
}

struct IncidentEdge<'a> {
    edge: &'a Edge,
    related: &'a Node,
    incoming: bool,
}

fn incident_edges<'a>(graph: &'a GraphFile, node_id: &str) -> Vec<IncidentEdge<'a>> {
    let mut edges = Vec::new();
    for edge in &graph.edges {
        if edge.source_id == node_id {
            if let Some(related) = graph.node_by_id(&edge.target_id) {
                edges.push(IncidentEdge {
                    edge,
                    related,
                    incoming: false,
                });
            }
        } else if edge.target_id == node_id
            && let Some(related) = graph.node_by_id(&edge.source_id)
        {
            edges.push(IncidentEdge {
                edge,
                related,
                incoming: true,
            });
        }
    }
    edges.sort_by(incident_edge_default_cmp);
    edges
}

fn incident_edge_default_cmp(
    left: &IncidentEdge<'_>,
    right: &IncidentEdge<'_>,
) -> std::cmp::Ordering {
    right
        .related
        .properties
        .importance
        .partial_cmp(&left.related.properties.importance)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| left.edge.relation.cmp(&right.edge.relation))
        .then_with(|| left.related.id.cmp(&right.related.id))
}

fn incident_edge_query_relevance(edge: &IncidentEdge<'_>, query_terms: &[String]) -> i64 {
    if query_terms.is_empty() {
        return 0;
    }
    let related = edge.related;
    let mut score = 0;
    score += query_overlap_score(&related.id, query_terms, 6);
    score += query_overlap_score(&related.name, query_terms, 5);
    score += query_overlap_score(&related.properties.description, query_terms, 2);
    score += query_overlap_score(&edge.edge.relation, query_terms, 2);
    score += query_overlap_score(&edge.edge.properties.detail, query_terms, 2);
    for alias in &related.properties.alias {
        score += query_overlap_score(alias, query_terms, 4);
    }
    score
}

fn query_overlap_score(value: &str, query_terms: &[String], weight: i64) -> i64 {
    if value.is_empty() || query_terms.is_empty() {
        return 0;
    }
    let value_terms: HashSet<String> = tokenize(value).into_iter().collect();
    if value_terms.is_empty() {
        return 0;
    }
    let matches = query_terms
        .iter()
        .filter(|term| value_terms.contains(term.as_str()))
        .count() as i64;
    matches * weight
}

fn summarize_relations(edges: &[IncidentEdge<'_>]) -> (String, String) {
    let mut out: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut incoming: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();

    for edge in edges {
        let bucket = if edge.incoming {
            &mut incoming
        } else {
            &mut out
        };
        *bucket.entry(edge.edge.relation.clone()).or_insert(0) += 1;
    }

    (join_relation_counts(&out), join_relation_counts(&incoming))
}

fn join_relation_counts(counts: &std::collections::BTreeMap<String, usize>) -> String {
    counts
        .iter()
        .take(3)
        .map(|(relation, count)| format!("{relation} x{count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[allow(dead_code)]
fn render_node_block(graph: &GraphFile, node: &Node, full: bool) -> String {
    render_node_block_with_query(graph, node, full, None)
}

fn render_node_block_with_query_ctx(
    graph: &GraphFile,
    node: &Node,
    full: bool,
    query: Option<&str>,
    ctx: &FindContext,
) -> String {
    let mut lines = Vec::new();
    let display_name = node_display_name(node);
    let generated = crate::validate::is_generated_node_type(&node.r#type);
    let is_metadata = is_default_graph_metadata_node(node);
    lines.push(format!(
        "# {} | {} [{}]",
        node.id,
        escape_cli_text(&display_name),
        node.r#type
    ));

    if !node.properties.alias.is_empty() {
        lines.push(format!(
            "aka: {}",
            node.properties
                .alias
                .iter()
                .map(|alias| escape_cli_text(alias))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    push_description_line(
        &mut lines,
        &node.properties.description,
        if full { None } else { Some(200) },
        Some(&display_name),
    );
    if full && !generated {
        if !domain_area_is_redundant(node) {
            lines.push(format!(
                "domain_area: {}",
                escape_cli_text(&node.properties.domain_area)
            ));
        }
        if !node.properties.provenance.is_empty() {
            lines.push(format!(
                "provenance: {}",
                escape_cli_text(&node.properties.provenance)
            ));
        }
        if let Some(confidence) = node.properties.confidence {
            lines.push(format!("confidence: {confidence}"));
        }
        lines.push(format!("importance: {}", node.properties.importance));
        if !node.properties.created_at.is_empty() {
            lines.push(format!("created_at: {}", node.properties.created_at));
        }
    }

    let facts_to_show = if full {
        node.properties.key_facts.len()
    } else if is_metadata {
        0
    } else {
        node.properties.key_facts.len().min(2)
    };
    for fact in node.properties.key_facts.iter().take(facts_to_show) {
        lines.push(format!("- {}", escape_cli_text(fact)));
    }
    let omitted = node
        .properties
        .key_facts
        .len()
        .saturating_sub(facts_to_show);
    if omitted > 0 && (full || !is_metadata) {
        lines.push(format!("... {omitted} more facts omitted"));
    }

    if full && !generated && !node.source_files.is_empty() {
        lines.push(format!(
            "sources: {}",
            node.source_files
                .iter()
                .map(|source| escape_cli_text(source))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    // Notes: O(1) via context note_indices (falls back to scan when node absent).
    if full {
        let attached_notes: Vec<&crate::graph::Note> =
            if let Some(node_idx) = ctx.node_index(&node.id) {
                ctx.note_indices(node_idx)
                    .iter()
                    .map(|&note_idx| &graph.notes[note_idx])
                    .collect()
            } else {
                graph
                    .notes
                    .iter()
                    .filter(|note| note.node_id == node.id)
                    .collect()
            };
        if !attached_notes.is_empty() {
            lines.push(format!("notes: {}", attached_notes.len()));
            for note in attached_notes {
                lines.extend(render_attached_note_lines(note));
            }
        }
    }

    for edge in outgoing_edges_ctx(graph, &node.id, full, query, ctx) {
        if let Some(target) = graph.node_by_id(&edge.target_id) {
            lines.extend(render_edge_lines("->", edge, target, full));
        }
    }
    for edge in incoming_edges_ctx(graph, &node.id, full, query, ctx) {
        if let Some(source) = graph.node_by_id(&edge.source_id) {
            lines.extend(render_edge_lines("<-", edge, source, full));
        }
    }

    lines.join("\n")
}

#[allow(dead_code)]
fn render_node_block_with_query(
    graph: &GraphFile,
    node: &Node,
    full: bool,
    query: Option<&str>,
) -> String {
    let ctx = FindContext::build(graph);
    render_node_block_with_query_ctx(graph, node, full, query, &ctx)
}

fn outgoing_edges<'a>(
    graph: &'a GraphFile,
    node_id: &str,
    full: bool,
    query: Option<&str>,
) -> Vec<&'a Edge> {
    let mut edges: Vec<&Edge> = graph
        .edges
        .iter()
        .filter(|edge| edge.source_id == node_id)
        .collect();
    if let Some(query) = query {
        let query_terms = text_norm::expand_query_terms(query);
        if !query_terms.is_empty() {
            edges.sort_by(|left, right| {
                let right_score = directed_edge_query_relevance(graph, right, false, &query_terms);
                let left_score = directed_edge_query_relevance(graph, left, false, &query_terms);
                right_score
                    .cmp(&left_score)
                    .then_with(|| left.relation.cmp(&right.relation))
                    .then_with(|| left.target_id.cmp(&right.target_id))
            });
        } else {
            edges.sort_by_key(|edge| (&edge.relation, &edge.target_id));
        }
    } else {
        edges.sort_by_key(|edge| (&edge.relation, &edge.target_id));
    }
    if !full {
        edges.truncate(3);
    }
    edges
}

fn incoming_edges<'a>(
    graph: &'a GraphFile,
    node_id: &str,
    full: bool,
    query: Option<&str>,
) -> Vec<&'a Edge> {
    let mut edges: Vec<&Edge> = graph
        .edges
        .iter()
        .filter(|edge| edge.target_id == node_id)
        .collect();
    if let Some(query) = query {
        let query_terms = text_norm::expand_query_terms(query);
        if !query_terms.is_empty() {
            edges.sort_by(|left, right| {
                let right_score = directed_edge_query_relevance(graph, right, true, &query_terms);
                let left_score = directed_edge_query_relevance(graph, left, true, &query_terms);
                right_score
                    .cmp(&left_score)
                    .then_with(|| left.relation.cmp(&right.relation))
                    .then_with(|| left.source_id.cmp(&right.source_id))
            });
        } else {
            edges.sort_by_key(|edge| (&edge.relation, &edge.source_id));
        }
    } else {
        edges.sort_by_key(|edge| (&edge.relation, &edge.source_id));
    }
    if !full {
        edges.truncate(3);
    }
    edges
}

fn directed_edge_query_relevance(
    graph: &GraphFile,
    edge: &Edge,
    incoming: bool,
    query_terms: &[String],
) -> i64 {
    let related = if incoming {
        graph.node_by_id(&edge.source_id)
    } else {
        graph.node_by_id(&edge.target_id)
    };
    let mut score = query_overlap_score(&edge.relation, query_terms, 2)
        + query_overlap_score(&edge.properties.detail, query_terms, 2);
    if let Some(node) = related {
        score += query_overlap_score(&node.id, query_terms, 6);
        score += query_overlap_score(&node.name, query_terms, 5);
        score += query_overlap_score(&node.properties.description, query_terms, 2);
        for alias in &node.properties.alias {
            score += query_overlap_score(alias, query_terms, 4);
        }
    }
    score
}

fn render_edge_lines(prefix: &str, edge: &Edge, related: &Node, full: bool) -> Vec<String> {
    let (arrow, relation) = if edge.relation.starts_with("NOT_") {
        (
            format!("{prefix}!"),
            edge.relation.trim_start_matches("NOT_"),
        )
    } else {
        (prefix.to_owned(), edge.relation.as_str())
    };

    let mut line = format!(
        "{arrow} {relation} | {} | {}",
        related.id,
        escape_cli_text(&related.name)
    );
    if !edge.properties.detail.is_empty() {
        line.push_str(" | ");
        let detail = escape_cli_text(&edge.properties.detail);
        if full {
            line.push_str(&detail);
        } else {
            line.push_str(&truncate(&detail, 80));
        }
    }
    let mut lines = vec![line];
    if full {
        if !edge.properties.valid_from.is_empty() {
            lines.push(format!("edge_valid_from: {}", edge.properties.valid_from));
        }
        if !edge.properties.valid_to.is_empty() {
            lines.push(format!("edge_valid_to: {}", edge.properties.valid_to));
        }
    }
    lines
}

fn truncate(value: &str, max_len: usize) -> String {
    let char_count = value.chars().count();
    if char_count <= max_len {
        return value.to_owned();
    }
    let truncated: String = value.chars().take(max_len.saturating_sub(3)).collect();
    format!("{truncated}...")
}

fn escape_cli_text(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

fn push_description_line(
    lines: &mut Vec<String>,
    description: &str,
    max_len: Option<usize>,
    display_name: Option<&str>,
) {
    if description.is_empty() {
        return;
    }
    if display_name.is_some_and(|name| description_is_redundant(description, name)) {
        return;
    }
    let escaped = escape_cli_text(description);
    let rendered = match max_len {
        Some(limit) => truncate(&escaped, limit),
        None => escaped,
    };
    lines.push(format!("desc: {rendered}"));
}

fn normalize_for_redundancy(value: &str) -> String {
    text_norm::normalize_text(value)
}

fn description_is_redundant(description: &str, display_name: &str) -> bool {
    let normalized_desc = normalize_for_redundancy(description);
    if normalized_desc.is_empty() {
        return false;
    }
    normalized_desc == normalize_for_redundancy(display_name)
}

fn domain_area_is_redundant(node: &Node) -> bool {
    if node.properties.domain_area.trim().is_empty() {
        return true;
    }
    let normalized_domain = normalize_for_redundancy(&node.properties.domain_area);
    if normalized_domain.is_empty() {
        return true;
    }
    normalized_domain == normalize_for_redundancy(&node.r#type)
        || normalized_domain == normalize_for_redundancy(&node.id)
}

fn is_default_graph_metadata_node(node: &Node) -> bool {
    node.r#type == "^" || node.id.starts_with("^:graph_")
}

fn render_attached_note_lines(note: &crate::graph::Note) -> Vec<String> {
    let mut lines = vec![format!("! {}", note.id)];
    if !note.body.is_empty() {
        lines.push(format!("note_body: {}", escape_cli_text(&note.body)));
    }
    if !note.tags.is_empty() {
        lines.push(format!(
            "note_tags: {}",
            note.tags
                .iter()
                .map(|tag| escape_cli_text(tag))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !note.author.is_empty() {
        lines.push(format!("note_author: {}", escape_cli_text(&note.author)));
    }
    if !note.created_at.is_empty() {
        lines.push(format!("note_created_at: {}", note.created_at));
    }
    if !note.provenance.is_empty() {
        lines.push(format!(
            "note_provenance: {}",
            escape_cli_text(&note.provenance)
        ));
    }
    if !note.source_files.is_empty() {
        lines.push(format!(
            "note_sources: {}",
            note.source_files
                .iter()
                .map(|source| escape_cli_text(source))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    lines
}

fn find_matches_with_index<'a>(
    graph: &'a GraphFile,
    query: &str,
    limit: usize,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> Vec<ScoredNode<'a>> {
    let context = FindContext::build(graph);
    let mut matches = find_all_matches_with_index(
        graph,
        &context,
        query,
        include_features,
        include_metadata,
        mode,
        index,
        tune,
    );
    matches.truncate(limit);
    matches
}

fn find_all_matches_with_index<'a>(
    graph: &'a GraphFile,
    context: &FindContext,
    query: &str,
    include_features: bool,
    include_metadata: bool,
    mode: FindMode,
    index: Option<&Bm25Index>,
    tune: Option<&FindTune>,
) -> Vec<ScoredNode<'a>> {
    let rewritten_query = rewrite_query(query);
    let fuzzy_query = if rewritten_query.is_empty() {
        query.to_owned()
    } else {
        rewritten_query
    };
    let mut candidates: Vec<RawCandidate<'a>> = match mode {
        FindMode::Fuzzy => {
            let pattern = Pattern::parse(&fuzzy_query, CaseMatching::Ignore, Normalization::Smart);
            let mut matcher = Matcher::new(Config::DEFAULT);
            graph
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, node)| node_is_searchable(node, include_features, include_metadata))
                .filter_map(|(node_idx, node)| {
                    score_node(
                        context,
                        graph,
                        node_idx,
                        &fuzzy_query,
                        &pattern,
                        &mut matcher,
                    )
                    .map(|score| RawCandidate {
                        node,
                        raw_relevance: score as f64,
                        lexical_boost: 0,
                    })
                })
                .collect()
        }
        FindMode::Bm25 => score_bm25_raw(
            graph,
            context,
            &fuzzy_query,
            include_features,
            include_metadata,
            index,
        ),
        FindMode::Hybrid => score_hybrid_raw(
            graph,
            context,
            &fuzzy_query,
            include_features,
            include_metadata,
            index,
            tune.copied().unwrap_or_default(),
        ),
    };
    boost_exact_id_candidate(&mut candidates, query);
    let mut scored: Vec<ScoredNode<'a>> = compose_scores(candidates);

    scored.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.node.id.cmp(&right.node.id))
    });
    let mut seen_ids = HashSet::new();
    scored.retain(|item| {
        let key = crate::validate::normalize_node_id(&item.node.id).to_ascii_lowercase();
        seen_ids.insert(key)
    });
    scored
}

/// Ranked-find exact-ID separation (task 11.6 gate failure).
///
/// When the trimmed query is exactly one candidate's stored ID (or its
/// normalized legacy-prefix equivalent), lift that candidate's raw score
/// well above the corpus max. `compose_scores` ln-normalizes against the
/// max, so this keeps the exact hit at normalized 1000 while near-max
/// neighbours (whose authority/importance boost could otherwise edge past
/// a lower-importance exact hit by a few points) drop clearly below.
/// Ambiguous normalized matches get no boost. Score composition
/// (`normalized + authority_applied`) is unchanged.
fn boost_exact_id_candidate(candidates: &mut [RawCandidate<'_>], query: &str) {
    let q = query.trim();
    if q.is_empty() || !q.contains(':') {
        return;
    }
    let normalized_q = crate::validate::normalize_node_id(q);
    let mut matches = candidates.iter().enumerate().filter(|(_, c)| {
        c.node.id == q || crate::validate::normalize_node_id(&c.node.id) == normalized_q
    });
    let Some((idx, _)) = matches.next() else {
        return;
    };
    if matches.next().is_some() {
        return;
    }
    let max_raw = candidates
        .iter()
        .map(|c| c.raw_relevance)
        .fold(0.0f64, f64::max);
    let boosted = (max_raw * 8.0).max(candidates[idx].raw_relevance * 8.0) + 1000.0;
    candidates[idx].raw_relevance = boosted;
}

fn compose_scores<'a>(candidates: Vec<RawCandidate<'a>>) -> Vec<ScoredNode<'a>> {
    let max_raw = candidates
        .iter()
        .map(|candidate| candidate.raw_relevance)
        .fold(0.0f64, f64::max);
    let max_raw_log = max_raw.ln_1p();

    candidates
        .into_iter()
        .filter_map(|candidate| {
            if candidate.raw_relevance <= 0.0 {
                return None;
            }
            let normalized_relevance = if max_raw_log > 0.0 {
                ((candidate.raw_relevance.ln_1p() / max_raw_log) * 1000.0).round() as i64
            } else {
                0
            };
            let importance = importance_boost(candidate.node);
            let authority_raw = importance;
            let relative_cap =
                ((normalized_relevance as f64) * SCORE_META_MAX_RATIO).round() as i64;
            let authority_cap = relative_cap.max(SCORE_META_MIN_CAP).min(SCORE_META_MAX_CAP);
            let authority_applied = authority_raw.clamp(-authority_cap, authority_cap);
            let final_score = normalized_relevance + authority_applied;

            Some(ScoredNode {
                score: final_score,
                node: candidate.node,
                breakdown: ScoreBreakdown {
                    raw_relevance: candidate.raw_relevance,
                    normalized_relevance,
                    lexical_boost: candidate.lexical_boost,
                    importance_boost: importance,
                    authority_raw,
                    authority_applied,
                    authority_cap,
                },
            })
        })
        .collect()
}

fn importance_boost(node: &Node) -> i64 {
    let normalized_importance = if (0.0..=1.0).contains(&node.properties.importance) {
        node.properties.importance
    } else if (1.0..=6.0).contains(&node.properties.importance) {
        (node.properties.importance - 1.0) / 5.0
    } else {
        node.properties.importance.clamp(0.0, 1.0)
    };
    let normalized = (normalized_importance - IMPORTANCE_NEUTRAL) * 2.0;
    (normalized * IMPORTANCE_MAX_ABS_BOOST).round() as i64
}

fn score_bm25_raw<'a>(
    graph: &'a GraphFile,
    context: &FindContext,
    query: &str,
    include_features: bool,
    include_metadata: bool,
    index: Option<&Bm25Index>,
) -> Vec<RawCandidate<'a>> {
    let terms = text_norm::expand_query_terms(query);
    if terms.is_empty() {
        return Vec::new();
    }

    // One BM25 implementation serves both the persisted index and a per-query
    // build, so cached and uncached ordering and scores cannot drift apart.
    let owned_index;
    let index = match index {
        Some(index) if index.matches_graph(graph) => index,
        _ => {
            owned_index = Bm25Index::build(graph);
            &owned_index
        }
    };

    let Some(stats) = index.prepare_query(&terms, include_features, include_metadata) else {
        return Vec::new();
    };

    // Candidate narrowing: documents containing a query term, plus one hop of
    // their neighbors because neighbor context is part of the ranking.
    let mut candidate_ids: BTreeSet<&str> = index
        .candidates(&stats)
        .into_iter()
        .map(|doc_idx| index.doc_id(doc_idx))
        .collect();
    let seeds: Vec<&str> = candidate_ids.iter().copied().collect();
    for seed in seeds {
        let Some(seed_idx) = context.node_index(seed) else {
            continue;
        };
        for &neighbor_idx in context.neighbor_indices(seed_idx) {
            let neighbor = &graph.nodes[neighbor_idx];
            if crate::index::node_is_searchable(
                &neighbor.r#type,
                include_features,
                include_metadata,
            ) {
                candidate_ids.insert(neighbor.id.as_str());
            }
        }
    }

    let mut scored = Vec::with_capacity(candidate_ids.len());
    // Neighbor scores repeat across candidates sharing a neighbor (hubs);
    // cache each neighbor's score once per evaluation.
    let mut neighbor_cache: HashMap<usize, f64> = HashMap::new();
    for node_id in candidate_ids {
        let Some(node_idx) = context.node_index(node_id) else {
            continue;
        };
        let node = &graph.nodes[node_idx];
        let self_score = index.self_score(node_id, &stats);
        let neighbor_score =
            best_neighbor_bm25_score(context, graph, node_idx, index, &stats, &mut neighbor_cache);
        let base_score =
            combine_bm25_components(context.fact_volume(node_idx), self_score, neighbor_score);
        if base_score <= 0.0 {
            continue;
        }
        let lexical_boost = index.lexical_boost(node_id, &stats);
        let proximity_boost = index.proximity_boost(node_id, &stats);
        scored.push(RawCandidate {
            node,
            raw_relevance: base_score * 100.0 + lexical_boost as f64 + proximity_boost as f64,
            lexical_boost: lexical_boost + proximity_boost,
        });
    }

    scored
}

fn score_hybrid_raw<'a>(
    graph: &'a GraphFile,
    context: &FindContext,
    query: &str,
    include_features: bool,
    include_metadata: bool,
    index: Option<&Bm25Index>,
    tune: FindTune,
) -> Vec<RawCandidate<'a>> {
    let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
    let mut matcher = Matcher::new(Config::DEFAULT);

    let mut fuzzy_raw = HashMap::new();
    for (node_idx, node) in graph
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node_is_searchable(node, include_features, include_metadata))
    {
        if let Some(score) = score_node(context, graph, node_idx, query, &pattern, &mut matcher) {
            fuzzy_raw.insert(node.id.as_str(), score as f64);
        }
    }

    let bm25_candidates = score_bm25_raw(
        graph,
        context,
        query,
        include_features,
        include_metadata,
        index,
    );
    let mut bm25_raw = HashMap::new();
    let mut lexical_boost = HashMap::new();
    for candidate in bm25_candidates {
        bm25_raw.insert(candidate.node.id.as_str(), candidate.raw_relevance);
        lexical_boost.insert(candidate.node.id.as_str(), candidate.lexical_boost);
    }

    let fuzzy_norm = normalize_raw_scores(&fuzzy_raw);
    let bm25_norm = normalize_raw_scores(&bm25_raw);
    let total_weight = (tune.bm25 + tune.fuzzy).max(0.0001);

    graph
        .nodes
        .iter()
        .filter(|node| node_is_searchable(node, include_features, include_metadata))
        .filter_map(|node| {
            let f = fuzzy_norm.get(node.id.as_str()).copied().unwrap_or(0.0);
            let b = bm25_norm.get(node.id.as_str()).copied().unwrap_or(0.0);
            let combined = ((tune.fuzzy * f) + (tune.bm25 * b)) / total_weight;
            if combined <= 0.0 {
                return None;
            }
            Some(RawCandidate {
                node,
                raw_relevance: combined * 1000.0,
                lexical_boost: lexical_boost.get(node.id.as_str()).copied().unwrap_or(0),
            })
        })
        .collect()
}

fn normalize_raw_scores<'a>(raw: &'a HashMap<&'a str, f64>) -> HashMap<&'a str, f64> {
    let max_raw = raw.values().copied().fold(0.0f64, f64::max);
    let max_log = max_raw.ln_1p();
    raw.iter()
        .map(|(id, value)| {
            let normalized = if max_log > 0.0 {
                value.ln_1p() / max_log
            } else {
                0.0
            };
            (*id, normalized.clamp(0.0, 1.0))
        })
        .collect()
}

fn node_is_searchable(node: &Node, include_features: bool, include_metadata: bool) -> bool {
    crate::index::node_is_searchable(&node.r#type, include_features, include_metadata)
}

fn fact_volume_normalizer(node: &Node) -> f64 {
    let fact_chars = node
        .properties
        .key_facts
        .iter()
        .map(|fact| fact.chars().count())
        .sum::<usize>() as f64;
    if fact_chars <= 0.0 {
        return 1.0;
    }
    let scaled = FACT_VOLUME_BASE_CHARS.sqrt() / fact_chars.sqrt();
    scaled.clamp(FACT_VOLUME_MIN_FACTOR, 1.0)
}

fn best_neighbor_bm25_score(
    context: &FindContext,
    graph: &GraphFile,
    node_idx: usize,
    index: &Bm25Index,
    stats: &crate::index::CorpusStats,
    neighbor_cache: &mut HashMap<usize, f64>,
) -> f64 {
    context
        .neighbor_indices(node_idx)
        .iter()
        .map(|&neighbor_idx| {
            *neighbor_cache
                .entry(neighbor_idx)
                .or_insert_with(|| index.neighbor_score(&graph.nodes[neighbor_idx].id, stats))
        })
        .fold(0.0f64, f64::max)
}

fn combine_bm25_components(fact_volume: f64, self_score: f64, neighbor_score: f64) -> f64 {
    let combined =
        BM25_SELF_CONTEXT_WEIGHT * self_score + BM25_NEIGHBOR_CONTEXT_WEIGHT * neighbor_score;
    combined * fact_volume
}

fn tokenize(text: &str) -> Vec<String> {
    text_norm::tokenize(text)
}

fn rewrite_query(query: &str) -> String {
    text_norm::expand_query_terms(query).join(" ")
}

fn score_node(
    context: &FindContext,
    graph: &GraphFile,
    node_idx: usize,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
) -> Option<u32> {
    let node = &graph.nodes[node_idx];
    let mut primary_score = 0;
    let mut primary_hits = 0;

    let id_score = score_primary_field(query, pattern, matcher, &node.id, 5);
    if id_score > 0 {
        primary_hits += 1;
    }
    primary_score += id_score;

    let name_score = score_primary_field(query, pattern, matcher, &node.name, 4);
    if name_score > 0 {
        primary_hits += 1;
    }
    primary_score += name_score;

    for alias in &node.properties.alias {
        let alias_score = score_primary_field(query, pattern, matcher, alias, 4);
        if alias_score > 0 {
            primary_hits += 1;
        }
        primary_score += alias_score;
    }

    let mut contextual_score = score_secondary_field(
        query,
        pattern,
        matcher,
        &node.properties.description,
        FUZZY_DESCRIPTION_WEIGHT,
    );
    let mut facts_score = 0;
    for fact in &node.properties.key_facts {
        facts_score += score_secondary_field(query, pattern, matcher, fact, FUZZY_FACT_WEIGHT);
    }
    let facts_factor = context.fact_volume(node_idx);
    contextual_score += ((facts_score as f64) * facts_factor).round() as u32;
    contextual_score += score_notes_context(context, graph, node_idx, query, pattern, matcher);

    let neighbor_context =
        score_neighbor_context(context, graph, node_idx, query, pattern, matcher)
            .min(FUZZY_NEIGHBOR_CONTEXT_CAP);
    contextual_score += neighbor_context / FUZZY_NEIGHBOR_CONTEXT_DIVISOR;

    if primary_hits == 0 {
        contextual_score /= FUZZY_NO_PRIMARY_CONTEXT_DIVISOR;
    }

    let total = primary_score + contextual_score;
    (total > 0).then_some(total)
}

fn score_notes_context(
    context: &FindContext,
    graph: &GraphFile,
    node_idx: usize,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
) -> u32 {
    let mut total = 0;
    for &note_idx in context.note_indices(node_idx) {
        let note = &graph.notes[note_idx];
        total += score_secondary_field(query, pattern, matcher, &note.body, FUZZY_NOTE_BODY_WEIGHT);
        for tag in &note.tags {
            total += score_secondary_field(query, pattern, matcher, tag, FUZZY_NOTE_TAG_WEIGHT);
        }
    }
    total
}

fn score_neighbor_context(
    context: &FindContext,
    graph: &GraphFile,
    node_idx: usize,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
) -> u32 {
    let mut best = 0;

    for &neighbor_idx in context.neighbor_indices(node_idx) {
        let neighbor = &graph.nodes[neighbor_idx];
        let mut score = score_secondary_field(query, pattern, matcher, &neighbor.id, 1)
            + score_secondary_field(query, pattern, matcher, &neighbor.name, 1)
            + score_secondary_field(query, pattern, matcher, &neighbor.properties.description, 1);

        for alias in &neighbor.properties.alias {
            score += score_secondary_field(query, pattern, matcher, alias, 1);
        }

        best = best.max(score);
    }

    best
}

fn score_field(pattern: &Pattern, matcher: &mut Matcher, value: &str) -> Option<u32> {
    if value.is_empty() {
        return None;
    }
    let mut buf = Vec::new();
    let haystack = Utf32Str::new(value, &mut buf);
    pattern.score(haystack, matcher)
}

fn score_primary_field(
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    value: &str,
    weight: u32,
) -> u32 {
    let bonus = textual_bonus(query, value);
    let fuzzy = score_field(pattern, matcher, value).unwrap_or(0);
    if bonus == 0 && fuzzy == 0 {
        return 0;
    }
    (fuzzy + bonus) * weight
}

fn score_secondary_field(
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    value: &str,
    weight: u32,
) -> u32 {
    let bonus = textual_bonus(query, value);
    let fuzzy = score_field(pattern, matcher, value).unwrap_or(0);
    if bonus == 0 && fuzzy == 0 {
        return 0;
    }
    (fuzzy + bonus / 2) * weight
}

fn textual_bonus(query: &str, value: &str) -> u32 {
    let query = query.trim().to_lowercase();
    let value = value.to_lowercase();

    if value == query {
        return 400;
    }
    if value.contains(&query) {
        return 200;
    }

    query
        .split_whitespace()
        .map(|token| {
            if value.contains(token) {
                80
            } else if is_subsequence(token, &value) {
                40
            } else {
                0
            }
        })
        .sum()
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    if needle.is_empty() {
        return false;
    }

    let mut chars = needle.chars();
    let mut current = match chars.next() {
        Some(ch) => ch,
        None => return false,
    };

    for ch in haystack.chars() {
        if ch == current {
            match chars.next() {
                Some(next) => current = next,
                None => return true,
            }
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_node(
        id: &str,
        name: &str,
        description: &str,
        key_facts: &[&str],
        alias: &[&str],
        importance: f64,
    ) -> Node {
        let mut properties = crate::graph::NodeProperties::default();
        properties.description = description.to_owned();
        properties.key_facts = key_facts.iter().map(|v| (*v).to_owned()).collect();
        properties.alias = alias.iter().map(|v| (*v).to_owned()).collect();
        properties.importance = importance;
        Node {
            id: id.to_owned(),
            r#type: "Concept".to_owned(),
            name: name.to_owned(),
            properties,
            source_files: Vec::new(),
        }
    }

    fn make_edge(source_id: &str, relation: &str, target_id: &str) -> Edge {
        Edge {
            source_id: source_id.to_owned(),
            relation: relation.to_owned(),
            target_id: target_id.to_owned(),
            properties: crate::graph::EdgeProperties::default(),
        }
    }

    #[test]
    fn exact_id_query_ranks_exact_node_first_despite_authority_gap() {
        // Regression (11.6): hybrid ranked find for a stored ID ranked a
        // high-importance neighbour 1027 above the exact node 1026.
        let exact = make_node(
            "datastore:dead_letter_queue",
            "Dead Letter Queue",
            "Parking lot",
            &["Messages kept fourteen days"],
            &[],
            0.7,
        );
        let neighbour = make_node(
            "process:dlq_replay",
            "Dead Letter Replay",
            "Reprocessing parked messages",
            &["Replay dead letter queue messages"],
            &[],
            0.8,
        );
        let mut graph = GraphFile::new("test");
        graph.nodes.push(exact);
        graph.nodes.push(neighbour);
        graph.edges.push(make_edge(
            "process:dlq_replay",
            "USES",
            "datastore:dead_letter_queue",
        ));
        for mode in [FindMode::Fuzzy, FindMode::Bm25, FindMode::Hybrid] {
            let context = FindContext::build(&graph);
            let results = find_all_matches_with_index(
                &graph,
                &context,
                "datastore:dead_letter_queue",
                false,
                false,
                mode,
                None,
                None,
            );
            assert_eq!(
                results.first().map(|r| r.node.id.as_str()),
                Some("datastore:dead_letter_queue"),
                "{mode:?}: {:?}",
                results
                    .iter()
                    .map(|r| (r.node.id.clone(), r.score))
                    .collect::<Vec<_>>()
            );
        }
    }

    fn score_for(results: &[ScoredNode<'_>], id: &str) -> i64 {
        results
            .iter()
            .find(|item| item.node.id == id)
            .map(|item| item.score)
            .expect("score for node")
    }

    #[test]
    fn textual_bonus_tiers_are_stable() {
        assert_eq!(textual_bonus("abc", "abc"), 400);
        assert_eq!(textual_bonus("abc", "xxabcxx"), 200);
        assert_eq!(textual_bonus("abc def", "aa abc and def zz"), 160);
        assert_eq!(textual_bonus("abc", "aXbYc"), 40);
        assert_eq!(textual_bonus("abc", "zzz"), 0);
    }

    #[test]
    fn tokenize_handles_unicode_casefolding() {
        let tokens = tokenize("ŁÓDŹ smart-home");
        assert_eq!(tokens, vec!["łódź", "smart", "home"]);
    }

    #[test]
    fn score_node_uses_key_facts_and_notes_without_primary_match() {
        let node = make_node(
            "concept:gateway",
            "Gateway",
            "",
            &["Autentykacja OAuth2 przez konto producenta"],
            &[],
            0.5,
        );
        let mut graph = GraphFile::new("test");
        graph.nodes.push(node.clone());
        graph.notes.push(crate::graph::Note {
            id: "note:oauth".to_owned(),
            node_id: node.id.clone(),
            body: "Token refresh przez OAuth2".to_owned(),
            tags: vec!["oauth2".to_owned()],
            ..Default::default()
        });

        let pattern = Pattern::parse(
            "oauth2 producenta",
            CaseMatching::Ignore,
            Normalization::Smart,
        );
        let context = FindContext::build(&graph);
        let mut matcher = Matcher::new(Config::DEFAULT);
        let score = score_node(
            &context,
            &graph,
            0,
            "oauth2 producenta",
            &pattern,
            &mut matcher,
        );
        assert!(score.is_some_and(|value| value > 0));

        let mut empty_graph = GraphFile::new("empty");
        empty_graph
            .nodes
            .push(make_node("concept:gateway", "Gateway", "", &[], &[], 0.5));
        let empty_context = FindContext::build(&empty_graph);
        let mut matcher = Matcher::new(Config::DEFAULT);
        let empty_score = score_node(
            &empty_context,
            &empty_graph,
            0,
            "oauth2 producenta",
            &pattern,
            &mut matcher,
        );
        assert!(empty_score.is_none());
    }

    fn counter_graph() -> GraphFile {
        let mut graph = GraphFile::new("counter");
        for i in 0..6 {
            graph.nodes.push(make_node(
                &format!("concept:n{i}"),
                &format!("Node {i} cache"),
                "cache storage index behavior",
                &["fact about cache"],
                &[],
                0.5,
            ));
        }
        graph
            .edges
            .push(make_edge("concept:n0", "USES", "concept:n1"));
        graph
            .edges
            .push(make_edge("concept:n1", "USES", "concept:n2"));
        graph
            .edges
            .push(make_edge("concept:n2", "USES", "concept:n3"));
        graph.notes.push(crate::graph::Note {
            id: "note:n0".to_owned(),
            node_id: "concept:n0".to_owned(),
            body: "cache note".to_owned(),
            tags: vec!["cache".to_owned()],
            ..Default::default()
        });
        graph
    }

    #[test]
    fn multi_query_find_builds_one_context_and_evaluates_once_per_query() {
        let graph = counter_graph();
        let queries = vec![
            "cache".to_owned(),
            "storage index".to_owned(),
            "node 3".to_owned(),
        ];

        context_counter::take();
        evaluation_counter::take();
        let _ = render_find_with_index_tuned(
            &graph,
            &queries,
            5,
            true,
            false,
            FindMode::Fuzzy,
            false,
            false,
            None,
            None,
        );
        assert_eq!(
            context_counter::take(),
            1,
            "one context per multi-query request"
        );
        assert_eq!(evaluation_counter::take(), 3, "one evaluation per query");

        context_counter::take();
        evaluation_counter::take();
        let _ =
            count_find_results_with_index(&graph, &queries, 5, true, false, FindMode::Bm25, None);
        assert_eq!(
            context_counter::take(),
            1,
            "one context per counting request"
        );
    }

    #[test]
    fn shared_context_preserves_per_query_results() {
        let graph = counter_graph();
        let queries = vec![
            "cache".to_owned(),
            "storage index".to_owned(),
            "node 3".to_owned(),
        ];
        for mode in [FindMode::Fuzzy, FindMode::Bm25, FindMode::Hybrid] {
            let context = FindContext::build(&graph);
            for query in &queries {
                let shared = evaluate_find_with_context(
                    &graph, &context, query, 5, true, false, mode, None, None,
                );
                let single = evaluate_find(&graph, query, 5, true, false, mode, None, None);
                assert_eq!(
                    shared.total, single.total,
                    "total drift for {query} in {mode:?}"
                );
                let shared_rows: Vec<(String, i64)> = shared
                    .rows
                    .iter()
                    .map(|row| (row.node.id.clone(), row.score))
                    .collect();
                let single_rows: Vec<(String, i64)> = single
                    .rows
                    .iter()
                    .map(|row| (row.node.id.clone(), row.score))
                    .collect();
                assert_eq!(
                    shared_rows, single_rows,
                    "row drift for {query} in {mode:?}"
                );
            }
        }
    }

    fn evaluation_rows(evaluation: &FindEvaluation) -> Vec<(String, i64, f64, i64)> {
        evaluation
            .rows
            .iter()
            .map(|row| {
                (
                    row.node.id.clone(),
                    row.score,
                    row.breakdown.raw_relevance,
                    row.breakdown.lexical_boost,
                )
            })
            .collect()
    }

    #[test]
    fn bm25_indexed_matches_uncached_scores() {
        let graph = counter_graph();
        let index = Bm25Index::build(&graph);
        let context = FindContext::build(&graph);
        for mode in [FindMode::Bm25, FindMode::Hybrid] {
            for query in ["cache", "storage index", "node 3 cache"] {
                let indexed = evaluate_find_with_context(
                    &graph,
                    &context,
                    query,
                    10,
                    true,
                    false,
                    mode,
                    Some(&index),
                    None,
                );
                let uncached = evaluate_find_with_context(
                    &graph, &context, query, 10, true, false, mode, None, None,
                );
                assert_eq!(
                    indexed.total, uncached.total,
                    "total drift {query} {mode:?}"
                );
                assert_eq!(
                    evaluation_rows(&indexed),
                    evaluation_rows(&uncached),
                    "score drift {query} {mode:?}"
                );
            }
        }
    }

    #[test]
    fn bm25_high_degree_hub_matches_between_indexed_and_uncached() {
        let mut graph = GraphFile::new("hub");
        graph.nodes.push(make_node(
            "concept:hub",
            "Hub",
            "plain connector node",
            &[],
            &[],
            0.5,
        ));
        for i in 0..200 {
            graph.nodes.push(make_node(
                &format!("concept:leaf{i}"),
                &format!("Leaf {i}"),
                "cache storage widget",
                &[],
                &[],
                0.5,
            ));
            graph
                .edges
                .push(make_edge("concept:hub", "HAS", &format!("concept:leaf{i}")));
        }
        let context = FindContext::build(&graph);
        let index = Bm25Index::build(&graph);
        for use_index in [true, false] {
            // Limit covers every leaf so the neighbor-only hub row is visible.
            let evaluation = evaluate_find_with_context(
                &graph,
                &context,
                "cache storage",
                250,
                true,
                false,
                FindMode::Bm25,
                use_index.then_some(&index),
                None,
            );
            let hub = evaluation
                .rows
                .iter()
                .find(|row| row.node.id == "concept:hub")
                .expect("hub matches through neighbor context");
            assert!(hub.score > 0, "hub score via neighbors must be positive");
        }
        let indexed = evaluate_find_with_context(
            &graph,
            &context,
            "cache storage",
            250,
            true,
            false,
            FindMode::Bm25,
            Some(&index),
            None,
        );
        let uncached = evaluate_find_with_context(
            &graph,
            &context,
            "cache storage",
            250,
            true,
            false,
            FindMode::Bm25,
            None,
            None,
        );
        assert_eq!(evaluation_rows(&indexed), evaluation_rows(&uncached));
    }

    #[test]
    fn find_results_stable_under_concurrent_writer() {
        let graph = counter_graph();
        let index = Bm25Index::build(&graph);
        let context = FindContext::build(&graph);
        let baseline = evaluate_find_with_context(
            &graph,
            &context,
            "cache",
            10,
            true,
            false,
            FindMode::Bm25,
            Some(&index),
            None,
        );

        let mut writer_graph = graph.clone();
        let writer = std::thread::spawn(move || {
            for round in 0..50 {
                if let Some(node) = writer_graph
                    .nodes
                    .iter_mut()
                    .find(|node| node.id == "concept:n0")
                {
                    node.properties.description = format!("mutated {round} cache");
                }
                let _ = Bm25Index::build(&writer_graph);
            }
        });

        for _ in 0..25 {
            let current = evaluate_find_with_context(
                &graph,
                &context,
                "cache",
                10,
                true,
                false,
                FindMode::Bm25,
                Some(&index),
                None,
            );
            assert_eq!(evaluation_rows(&current), evaluation_rows(&baseline));
        }
        writer.join().expect("writer thread panics");
    }

    #[test]
    fn render_annotate_prefers_alias_and_name_matches() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "concept:refrigerator",
            "Lodowka",
            "",
            &[],
            &["Fridge"],
            0.5,
        ));
        graph.nodes.push(make_node(
            "concept:authentication",
            "Authentication",
            "",
            &[],
            &["Login"],
            0.5,
        ));

        let rendered = render_annotate(&graph, "Uh, we need the fridge and login flow.");
        assert!(rendered.contains("fridge{{kg:test|K:refrigerator}}"));
        assert!(rendered.contains("login{{kg:test|K:authentication}}"));
        assert!(!rendered.contains("Uh{{kg:"));
    }

    #[test]
    fn render_annotate_keeps_only_best_non_overlapping_span() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "concept:home_assistant",
            "Smart Home API",
            "",
            &[],
            &[],
            0.5,
        ));
        graph
            .nodes
            .push(make_node("concept:home", "Home", "", &[], &[], 0.5));

        let rendered = render_annotate(&graph, "smart home api");
        assert!(rendered.contains("smart home api{{kg:test|K:home_assistant}}"));
        assert!(!rendered.contains("home{{kg:"));
    }

    #[test]
    fn render_annotate_skips_filler_only_text() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "concept:refrigerator",
            "Lodowka",
            "",
            &[],
            &["Fridge"],
            0.5,
        ));

        let rendered = render_annotate(&graph, "uh wiesz generalnie");
        assert_eq!(rendered.trim_end(), "uh wiesz generalnie");
    }

    #[test]
    fn render_annotate_matches_stable_ids_phrase() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "rule:stable_ids",
            "Stable IDs",
            "",
            &[],
            &[],
            0.5,
        ));

        let rendered = render_annotate(&graph, "stable id");
        assert!(rendered.contains("stable id{{kg:test|K:stable_ids}}"));
    }

    #[test]
    fn render_annotate_keeps_multiword_alias_with_leading_stopword() {
        let mut graph = GraphFile::new("test");
        let mut node = make_node(
            "feature:defrost",
            "Defrost system",
            "",
            &[],
            &["No frost"],
            0.5,
        );
        node.r#type = "Feature".to_owned();
        graph.nodes.push(node);

        let rendered = render_annotate(&graph, "Mam lodowke no frost na 230V.");
        assert!(rendered.contains("no frost{{kg:test|F:defrost}}"));
        assert_eq!(rendered.matches("{{kg:").count(), 1);
    }

    #[test]
    fn score_bm25_respects_importance_boost_for_equal_documents() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "concept:high",
            "High",
            "smart home api",
            &[],
            &[],
            1.0,
        ));
        graph.nodes.push(make_node(
            "concept:low",
            "Low",
            "smart home api",
            &[],
            &[],
            0.0,
        ));

        let context = FindContext::build(&graph);
        let results = find_all_matches_with_index(
            &graph,
            &context,
            "smart home api",
            true,
            false,
            FindMode::Bm25,
            None,
            None,
        );
        let high_score = score_for(&results, "concept:high");
        let low_score = score_for(&results, "concept:low");
        assert!(high_score > low_score);
    }

    #[test]
    fn bm25_prefers_self_match_over_neighbor_only_match() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "concept:self_hit",
            "Batch plugin output directory",
            "",
            &["BatchPlugin OUTPUT_DIR rule in WebLogic path"],
            &[],
            0.5,
        ));
        graph.nodes.push(make_node(
            "concept:hub",
            "Integration Hub",
            "gateway for many systems",
            &[],
            &[],
            0.5,
        ));
        graph.nodes.push(make_node(
            "concept:neighbor_hit",
            "BatchPlugin OUTPUT_DIR in WebLogic",
            "",
            &[],
            &[],
            0.5,
        ));
        graph
            .edges
            .push(make_edge("concept:hub", "HAS", "concept:neighbor_hit"));

        let context = FindContext::build(&graph);
        let results = find_all_matches_with_index(
            &graph,
            &context,
            "BatchPlugin OUTPUT_DIR WebLogic",
            true,
            false,
            FindMode::Bm25,
            None,
            None,
        );

        assert!(results.iter().any(|item| item.node.id == "concept:hub"));
        assert!(score_for(&results, "concept:self_hit") > score_for(&results, "concept:hub"));
    }

    #[test]
    fn link_rendering_sorts_incident_edges_by_query_relevance() {
        let mut graph = GraphFile::new("test");
        graph
            .nodes
            .push(make_node("concept:center", "Center", "", &[], &[], 0.5));
        graph.nodes.push(make_node(
            "concept:relevant",
            "Push notification template",
            "",
            &[],
            &[],
            0.2,
        ));
        graph.nodes.push(make_node(
            "concept:irrelevant_a",
            "Billing ledger",
            "",
            &[],
            &[],
            0.9,
        ));
        graph.nodes.push(make_node(
            "concept:irrelevant_b",
            "Audit trail",
            "",
            &[],
            &[],
            0.8,
        ));
        graph
            .edges
            .push(make_edge("concept:center", "HAS", "concept:irrelevant_a"));
        graph
            .edges
            .push(make_edge("concept:center", "HAS", "concept:irrelevant_b"));
        graph
            .edges
            .push(make_edge("concept:center", "HAS", "concept:relevant"));

        let center = graph.node_by_id("concept:center").expect("center node");
        let lines = render_node_link_lines(&graph, center, 2, Some("push notification template"));

        let first_edge = lines
            .iter()
            .find(|line| line.starts_with("-> "))
            .expect("first edge line");
        assert!(first_edge.contains("concept:relevant"));
    }

    #[test]
    fn final_score_caps_authority_boost_for_weak_relevance() {
        let weak = make_node("concept:weak", "Weak", "smart home api", &[], &[], 1.0);
        let strong = make_node(
            "concept:strong",
            "Strong",
            "smart home api smart home api smart home api smart home api",
            &[],
            &[],
            0.5,
        );
        let candidates = vec![
            RawCandidate {
                node: &weak,
                raw_relevance: 1.0,
                lexical_boost: 0,
            },
            RawCandidate {
                node: &strong,
                raw_relevance: 1.0e12,
                lexical_boost: 0,
            },
        ];
        let scored = compose_scores(candidates);
        let weak_scored = scored
            .iter()
            .find(|item| item.node.id == "concept:weak")
            .expect("weak node");
        assert_eq!(
            weak_scored.breakdown.authority_applied,
            weak_scored.breakdown.authority_cap
        );
        assert!(weak_scored.breakdown.authority_raw > weak_scored.breakdown.authority_cap);
    }

    #[test]
    fn importance_boost_has_expected_range() {
        let high_importance = make_node("concept:high", "High", "", &[], &[], 1.0);
        let low_importance = make_node("concept:low", "Low", "", &[], &[], 0.0);
        assert_eq!(importance_boost(&high_importance), 66);
        assert_eq!(importance_boost(&low_importance), -66);
    }

    #[test]
    fn find_deduplicates_results_by_node_id_for_single_query() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "concept:rule",
            "Business Rule",
            "Rule for billing decisions",
            &["Business rule validation"],
            &["billing rule"],
            0.5,
        ));
        graph.nodes.push(make_node(
            "concept:rule",
            "Business Rule Duplicate",
            "Duplicate record with same id",
            &["Business rule duplicate"],
            &[],
            0.5,
        ));

        let context = FindContext::build(&graph);
        let results = find_all_matches_with_index(
            &graph,
            &context,
            "business rule",
            true,
            false,
            FindMode::Hybrid,
            None,
            None,
        );
        let rule_hits = results
            .iter()
            .filter(|item| item.node.id == "concept:rule")
            .count();
        assert_eq!(rule_hits, 1);
    }

    #[test]
    fn hybrid_score_does_not_change_when_only_vector_weight_changes() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "concept:auth",
            "Authentication Rule",
            "Business rule for authentication",
            &["auth rule"],
            &["login policy"],
            0.5,
        ));

        let context = FindContext::build(&graph);
        let with_vector = find_all_matches_with_index(
            &graph,
            &context,
            "authentication rule",
            true,
            false,
            FindMode::Hybrid,
            None,
            Some(&FindTune {
                bm25: 0.55,
                fuzzy: 0.35,
                vector: 1.0,
            }),
        );
        let no_vector = find_all_matches_with_index(
            &graph,
            &context,
            "authentication rule",
            true,
            false,
            FindMode::Hybrid,
            None,
            Some(&FindTune {
                bm25: 0.55,
                fuzzy: 0.35,
                vector: 0.0,
            }),
        );

        assert_eq!(with_vector.len(), 1);
        assert_eq!(no_vector.len(), 1);
        assert_eq!(with_vector[0].score, no_vector[0].score);
    }

    #[test]
    fn find_hides_metadata_nodes_unless_enabled() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(make_node(
            "^:graph_info",
            "Graph Metadata",
            "Internal metadata",
            &["graph_uuid=abc123"],
            &[],
            0.5,
        ));
        if let Some(meta) = graph
            .nodes
            .iter_mut()
            .find(|node| node.id == "^:graph_info")
        {
            meta.r#type = "^".to_owned();
        }

        let context = FindContext::build(&graph);
        let hidden = find_all_matches_with_index(
            &graph,
            &context,
            "graph uuid",
            true,
            false,
            FindMode::Hybrid,
            None,
            None,
        );
        assert!(hidden.is_empty());

        let shown = find_all_matches_with_index(
            &graph,
            &context,
            "graph uuid",
            true,
            true,
            FindMode::Hybrid,
            None,
            None,
        );
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].node.id, "^:graph_info");
    }

    #[test]
    fn adaptive_node_rendering_keeps_non_full_shape_even_when_size_allows_more() {
        let mut graph = GraphFile::new("test");
        let mut node = make_node(
            "concept:thermostat",
            "Thermostat",
            "Thermostat",
            &["fact one", "fact two", "fact three"],
            &[],
            0.5,
        );
        node.properties.domain_area = "Concept".to_owned();
        node.source_files = vec!["src/domain.rs".to_owned()];
        graph.nodes.push(node.clone());

        let rendered = render_node_adaptive(&graph, &node, Some(12_000));
        assert!(!rendered.contains("sources:"));
        assert!(!rendered.contains("importance:"));
        assert!(!rendered.contains("domain_area:"));
        assert!(!rendered.contains("desc:"));
    }

    #[test]
    fn non_full_render_suppresses_redundant_description_and_metadata_noise() {
        let mut graph = GraphFile::new("test");
        let mut node = make_node(
            "^:graph_info",
            "Graph Metadata",
            "Graph metadata",
            &["graph_uuid=abc", "version=1"],
            &[],
            0.5,
        );
        node.r#type = "^".to_owned();
        graph.nodes.push(node.clone());

        let rendered = render_node(&graph, &node, false);
        assert!(!rendered.contains("desc:"));
        assert!(!rendered.contains("- graph_uuid=abc"));
        assert!(!rendered.contains("... 2 more facts omitted"));
    }

    #[test]
    fn adaptive_find_single_result_keeps_non_full_shape_with_large_budget() {
        let mut graph = GraphFile::new("test");
        let mut node = make_node(
            "concept:thermostat",
            "Thermostat Controller",
            "Controls temperature profile",
            &["supports eco mode"],
            &[],
            0.9,
        );
        node.properties.domain_area = "iot_controls".to_owned();
        node.properties.created_at = "2026-01-01T00:00:00Z".to_owned();
        node.source_files = vec!["src/hvac.rs".to_owned()];
        graph.nodes.push(node);

        let rendered = render_find_adaptive_with_index(
            &graph,
            &["thermostat".to_owned()],
            5,
            true,
            false,
            FindMode::Hybrid,
            Some(12_000),
            false,
            None,
        );

        assert!(rendered.contains("? thermostat"));
        assert!(rendered.contains("# concept:thermostat"));
        assert!(rendered.contains("desc: Controls temperature profile"));
        assert!(!rendered.contains("importance:"));
        assert!(!rendered.contains("sources:"));
        assert!(!rendered.contains("created_at:"));
    }

    #[test]
    fn adaptive_find_multi_result_keeps_non_full_shape_with_large_budget() {
        let mut graph = GraphFile::new("test");
        let mut left = make_node(
            "concept:cooling_a",
            "Cooling A",
            "Cooling profile alpha",
            &["shared fact"],
            &[],
            0.8,
        );
        left.source_files = vec!["src/cooling/a.rs".to_owned()];
        let mut right = make_node(
            "concept:cooling_b",
            "Cooling B",
            "Cooling profile beta",
            &["shared fact"],
            &[],
            0.7,
        );
        right.source_files = vec!["src/cooling/b.rs".to_owned()];
        graph.nodes.push(left);
        graph.nodes.push(right);

        let rendered = render_find_adaptive_with_index(
            &graph,
            &["cooling".to_owned()],
            5,
            true,
            false,
            FindMode::Hybrid,
            Some(12_000),
            false,
            None,
        );

        assert!(rendered.contains("? cooling"));
        assert!(rendered.contains("# concept:cooling_a"));
        assert!(rendered.contains("# concept:cooling_b"));
        assert!(!rendered.contains("importance:"));
        assert!(!rendered.contains("sources:"));
    }

    fn incident_signature(edges: &[IncidentEdge<'_>]) -> Vec<(String, String, bool)> {
        edges
            .iter()
            .map(|e| (e.edge.relation.clone(), e.related.id.clone(), e.incoming))
            .collect()
    }

    fn edge_signature(edges: &[&Edge]) -> Vec<(String, String, String)> {
        edges
            .iter()
            .map(|e| (e.source_id.clone(), e.target_id.clone(), e.relation.clone()))
            .collect()
    }

    #[test]
    fn ctx_edge_scanners_match_legacy_scanners() {
        let mut graph = counter_graph();
        for i in 0..16 {
            graph.nodes.push(make_node(
                &format!("concept:leaf{i}"),
                &format!("Leaf {i}"),
                "leaf cache",
                &[],
                &[],
                0.4,
            ));
            graph
                .edges
                .push(make_edge("concept:n1", "HAS", &format!("concept:leaf{i}")));
        }
        // self-loop + incoming edge for branch coverage
        graph
            .edges
            .push(make_edge("concept:n2", "SELF", "concept:n2"));
        graph
            .edges
            .push(make_edge("concept:n4", "INTO", "concept:n1"));
        let ctx = FindContext::build(&graph);

        for node in &graph.nodes {
            let legacy_inc = incident_edges(&graph, &node.id);
            let ctx_inc = incident_edges_ctx(&graph, &node.id, &ctx);
            assert_eq!(
                incident_signature(&legacy_inc),
                incident_signature(&ctx_inc),
                "incident drift for {}",
                node.id
            );

            let legacy_out: Vec<&Edge> = outgoing_edges(&graph, &node.id, true, None);
            let ctx_out: Vec<&Edge> = outgoing_edges_ctx(&graph, &node.id, true, None, &ctx);
            assert_eq!(
                edge_signature(&legacy_out),
                edge_signature(&ctx_out),
                "outgoing drift for {}",
                node.id
            );

            let legacy_in: Vec<&Edge> = incoming_edges(&graph, &node.id, true, None);
            let ctx_in: Vec<&Edge> = incoming_edges_ctx(&graph, &node.id, true, None, &ctx);
            assert_eq!(
                edge_signature(&legacy_in),
                edge_signature(&ctx_in),
                "incoming drift for {}",
                node.id
            );

            // with query ordering as well
            let legacy_out_q = outgoing_edges(&graph, &node.id, false, Some("cache"));
            let ctx_out_q = outgoing_edges_ctx(&graph, &node.id, false, Some("cache"), &ctx);
            assert_eq!(
                edge_signature(&legacy_out_q),
                edge_signature(&ctx_out_q),
                "outgoing-query drift for {}",
                node.id
            );
        }

        // render parity: ctx path equals public path output for full + adaptive
        let eval = evaluate_find_with_context(
            &graph,
            &ctx,
            "cache",
            5,
            true,
            false,
            FindMode::Bm25,
            None,
            None,
        );
        let legacy_full = render_find_evaluations(&graph, std::slice::from_ref(&eval), true, false);
        let ctx_full =
            render_find_evaluations_ctx(&graph, std::slice::from_ref(&eval), true, false, &ctx);
        assert_eq!(legacy_full, ctx_full, "full render drift");
        let legacy_ad = render_find_adaptive_evaluations(
            &graph,
            std::slice::from_ref(&eval),
            Some(2000),
            false,
        );
        let ctx_ad = render_find_adaptive_evaluations_ctx(
            &graph,
            std::slice::from_ref(&eval),
            Some(2000),
            false,
            &ctx,
        );
        assert_eq!(legacy_ad, ctx_ad, "adaptive render drift");
    }

    #[test]
    fn full_render_keeps_non_redundant_domain_area() {
        let mut graph = GraphFile::new("test");
        let mut node = make_node(
            "concept:thermostat",
            "Thermostat",
            "Thermostat node",
            &[],
            &[],
            0.5,
        );
        node.properties.domain_area = "hvac_controls".to_owned();
        graph.nodes.push(node.clone());

        let rendered = render_node(&graph, &node, true);
        assert!(rendered.contains("domain_area: hvac_controls"));
    }

    #[test]
    fn supplied_index_with_different_graph_content_is_not_used() {
        let mut graph = GraphFile::new("stale-supplied-index");
        graph.nodes.push(make_node(
            "concept:alpha",
            "Alpha",
            "alpha storage content",
            &[],
            &[],
            0.5,
        ));
        graph.nodes.push(make_node(
            "concept:beta",
            "Beta",
            "beta storage content",
            &[],
            &[],
            0.5,
        ));
        graph.refresh_counts();

        let mut changed = graph.clone();
        changed.nodes[0].properties.description = "unrelated replacement text".to_owned();
        let stale = Bm25Index::build(&changed);
        assert_eq!(stale.doc_count, graph.nodes.len());

        let with_stale = evaluate_find(
            &graph,
            "storage",
            10,
            true,
            false,
            FindMode::Bm25,
            Some(&stale),
            None,
        );
        let uncached = evaluate_find(
            &graph,
            "storage",
            10,
            true,
            false,
            FindMode::Bm25,
            None,
            None,
        );
        let summarize = |evaluation: &FindEvaluation| -> Vec<(String, i64)> {
            evaluation
                .rows
                .iter()
                .map(|row| (row.node.id.clone(), row.score))
                .collect()
        };
        assert_eq!(summarize(&with_stale), summarize(&uncached));
    }
}

/// Incident edges using precomputed context indices (avoids graph scans).
fn incident_edges_ctx<'a>(
    graph: &'a GraphFile,
    node_id: &str,
    ctx: &'a FindContext,
) -> Vec<IncidentEdge<'a>> {
    if let Some(node_idx) = ctx.node_index(node_id) {
        let mut edges = Vec::new();
        for &edge_idx in ctx.incident_edge_indices(node_idx) {
            let edge = &graph.edges[edge_idx];
            if edge.source_id == node_id {
                if let Some(related) = graph.node_by_id(&edge.target_id) {
                    edges.push(IncidentEdge {
                        edge,
                        related,
                        incoming: false,
                    });
                }
            } else if edge.target_id == node_id
                && let Some(related) = graph.node_by_id(&edge.source_id)
            {
                edges.push(IncidentEdge {
                    edge,
                    related,
                    incoming: true,
                });
            }
        }
        edges.sort_by(incident_edge_default_cmp);
        edges
    } else {
        incident_edges(graph, node_id)
    }
}

/// Outgoing edges using precomputed context indices.
pub fn outgoing_edges_ctx<'a>(
    graph: &'a GraphFile,
    node_id: &str,
    full: bool,
    query: Option<&str>,
    ctx: &'a FindContext,
) -> Vec<&'a Edge> {
    if let Some(node_idx) = ctx.node_index(node_id) {
        let mut edges: Vec<&Edge> = ctx
            .outgoing_edge_indices(node_idx)
            .iter()
            .filter_map(|&edge_idx| {
                let edge = &graph.edges[edge_idx];
                if edge.source_id == node_id {
                    Some(edge)
                } else {
                    None
                }
            })
            .collect();
        sort_directed_edges(graph, &mut edges, false, query);
        if !full {
            edges.truncate(3);
        }
        edges
    } else {
        outgoing_edges(graph, node_id, full, query)
    }
}

/// Incoming edges using precomputed context indices.
pub fn incoming_edges_ctx<'a>(
    graph: &'a GraphFile,
    node_id: &str,
    full: bool,
    query: Option<&str>,
    ctx: &'a FindContext,
) -> Vec<&'a Edge> {
    if let Some(node_idx) = ctx.node_index(node_id) {
        let mut edges: Vec<&Edge> = ctx
            .incoming_edge_indices(node_idx)
            .iter()
            .filter_map(|&edge_idx| {
                let edge = &graph.edges[edge_idx];
                if edge.target_id == node_id {
                    Some(edge)
                } else {
                    None
                }
            })
            .collect();
        sort_directed_edges(graph, &mut edges, true, query);
        if !full {
            edges.truncate(3);
        }
        edges
    } else {
        incoming_edges(graph, node_id, full, query)
    }
}

fn sort_directed_edges(
    graph: &GraphFile,
    edges: &mut [&Edge],
    incoming: bool,
    query: Option<&str>,
) {
    if let Some(query) = query {
        let query_terms = text_norm::expand_query_terms(query);
        if !query_terms.is_empty() {
            edges.sort_by(|left, right| {
                let right_score =
                    directed_edge_query_relevance(graph, right, incoming, &query_terms);
                let left_score = directed_edge_query_relevance(graph, left, incoming, &query_terms);
                right_score.cmp(&left_score).then_with(|| {
                    if incoming {
                        left.relation
                            .cmp(&right.relation)
                            .then_with(|| left.source_id.cmp(&right.source_id))
                    } else {
                        left.relation
                            .cmp(&right.relation)
                            .then_with(|| left.target_id.cmp(&right.target_id))
                    }
                })
            });
            return;
        }
    }
    edges.sort_by_key(|edge| {
        if incoming {
            (edge.relation.as_str(), edge.source_id.as_str())
        } else {
            (edge.relation.as_str(), edge.target_id.as_str())
        }
    });
}
