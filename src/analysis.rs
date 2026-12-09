use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;
use strsim::normalized_levenshtein;

use crate::cli::{
    DuplicatesArgs, EdgeGapsArgs, MissingDescriptionsArgs, MissingFactsArgs, MissingFactsSort,
    StatsArgs,
};
use crate::graph::{GraphFile, Node};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

pub fn filtered_nodes<'a>(
    graph: &'a GraphFile,
    node_types: &[String],
    include_features: bool,
) -> Vec<&'a Node> {
    graph
        .nodes
        .iter()
        .filter(|node| node.r#type != "^")
        .filter(|node| include_features || node.r#type != "Feature")
        .filter(|node| node_types.is_empty() || node_types.iter().any(|t| t == &node.r#type))
        .collect()
}

pub fn edge_counts(graph: &GraphFile) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for edge in &graph.edges {
        *counts.entry(edge.source_id.as_str()).or_insert(0) += 1;
        *counts.entry(edge.target_id.as_str()).or_insert(0) += 1;
    }
    counts
}

// ---------------------------------------------------------------------------
// Renderers
// ---------------------------------------------------------------------------

/// Typed statistics snapshot; rendering is a separate adapter.
#[derive(Debug, Clone, Serialize)]
pub struct StatsSnapshot {
    pub nodes: usize,
    pub edges: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_type: Option<BTreeMap<String, usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_relation: Option<BTreeMap<String, usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<usize>,
}

pub fn compute_stats(graph: &GraphFile, args: &StatsArgs) -> StatsSnapshot {
    let nodes = filtered_nodes(graph, &[], args.include_features);
    let node_ids: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();

    let by_type = args.by_type.then(|| {
        let mut counts = BTreeMap::<String, usize>::new();
        for node in &nodes {
            *counts.entry(node.r#type.clone()).or_insert(0) += 1;
        }
        counts
    });

    let by_relation = args.by_relation.then(|| {
        let mut counts = BTreeMap::<String, usize>::new();
        for edge in &graph.edges {
            if node_ids.contains(edge.source_id.as_str())
                && node_ids.contains(edge.target_id.as_str())
            {
                *counts.entry(edge.relation.clone()).or_insert(0) += 1;
            }
        }
        counts
    });

    let sources = args.show_sources.then(|| {
        let mut sources = BTreeSet::new();
        for node in &nodes {
            for source in &node.source_files {
                sources.insert(source.clone());
            }
        }
        sources.len()
    });
    let node_count = nodes.len();

    StatsSnapshot {
        nodes: node_count,
        edges: graph.edges.len(),
        by_type,
        by_relation,
        sources,
    }
}

pub fn render_stats_snapshot(snapshot: &StatsSnapshot) -> String {
    let mut lines = vec!["= stats".to_owned()];
    lines.push(format!("nodes: {}", snapshot.nodes));
    lines.push(format!("edges: {}", snapshot.edges));
    if let Some(by_type) = &snapshot.by_type {
        lines.push("types:".to_owned());
        for (node_type, count) in by_type {
            lines.push(format!("  - {node_type}: {count}"));
        }
    }
    if let Some(by_relation) = &snapshot.by_relation {
        lines.push("relations:".to_owned());
        for (relation, count) in by_relation {
            lines.push(format!("  - {relation}: {count}"));
        }
    }
    if let Some(sources) = snapshot.sources {
        lines.push(format!("sources: {sources}"));
    }
    format!("{}\n", lines.join("\n"))
}

#[cfg(test)]
pub fn render_stats(graph: &GraphFile, args: &StatsArgs) -> String {
    render_stats_snapshot(&compute_stats(graph, args))
}

pub fn render_missing_descriptions(graph: &GraphFile, args: &MissingDescriptionsArgs) -> String {
    let mut missing: Vec<&Node> = filtered_nodes(graph, &args.node_types, args.include_features)
        .into_iter()
        .filter(|node| node.properties.description.trim().is_empty())
        .collect();
    missing.sort_by_key(|node| (node.r#type.clone(), node.id.clone()));

    let mut lines = vec![format!("= missing-descriptions ({})", missing.len())];
    for node in missing.into_iter().take(args.limit) {
        lines.push(format!("- {} | {} | {}", node.r#type, node.id, node.name));
    }
    format!("{}\n", lines.join("\n"))
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeSummary {
    pub node_type: String,
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
struct MissingDescriptionsResponse {
    total: usize,
    nodes: Vec<NodeSummary>,
}

pub fn missing_descriptions_value(
    graph: &GraphFile,
    args: &MissingDescriptionsArgs,
) -> serde_json::Value {
    let mut missing: Vec<&Node> = filtered_nodes(graph, &args.node_types, args.include_features)
        .into_iter()
        .filter(|node| node.properties.description.trim().is_empty())
        .collect();
    missing.sort_by_key(|node| (node.r#type.clone(), node.id.clone()));
    let total = missing.len();
    let nodes = missing
        .into_iter()
        .take(args.limit)
        .map(|node| NodeSummary {
            node_type: node.r#type.clone(),
            id: node.id.clone(),
            name: node.name.clone(),
        })
        .collect();
    serde_json::to_value(MissingDescriptionsResponse { total, nodes }).unwrap_or_default()
}

pub fn render_missing_descriptions_json(
    graph: &GraphFile,
    args: &MissingDescriptionsArgs,
) -> String {
    serde_json::to_string_pretty(&missing_descriptions_value(graph, args))
        .unwrap_or_else(|_| "{}".to_owned())
}

pub fn render_missing_facts(graph: &GraphFile, args: &MissingFactsArgs) -> String {
    let counts = edge_counts(graph);
    let mut missing: Vec<(&Node, usize)> =
        filtered_nodes(graph, &args.node_types, args.include_features)
            .into_iter()
            .filter(|node| node.properties.key_facts.is_empty())
            .map(|node| (node, counts.get(node.id.as_str()).copied().unwrap_or(0)))
            .collect();

    match args.sort {
        MissingFactsSort::Edges => {
            missing.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        }
        MissingFactsSort::Id => {
            missing.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        }
    }

    let mut lines = vec![format!("= missing-facts ({})", missing.len())];
    for (node, edge_count) in missing.into_iter().take(args.limit) {
        lines.push(format!(
            "- {} | {} | {} | edges:{}",
            node.r#type, node.id, node.name, edge_count
        ));
    }
    format!("{}\n", lines.join("\n"))
}

#[derive(Debug, Serialize)]
struct MissingFactsEntry {
    node_type: String,
    id: String,
    name: String,
    edge_count: usize,
}

#[derive(Debug, Serialize)]
struct MissingFactsResponse {
    total: usize,
    nodes: Vec<MissingFactsEntry>,
}

pub fn missing_facts_value(graph: &GraphFile, args: &MissingFactsArgs) -> serde_json::Value {
    let counts = edge_counts(graph);
    let mut missing: Vec<(&Node, usize)> =
        filtered_nodes(graph, &args.node_types, args.include_features)
            .into_iter()
            .filter(|node| node.properties.key_facts.is_empty())
            .map(|node| (node, counts.get(node.id.as_str()).copied().unwrap_or(0)))
            .collect();

    match args.sort {
        MissingFactsSort::Edges => {
            missing.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        }
        MissingFactsSort::Id => {
            missing.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        }
    }

    let total = missing.len();
    let nodes = missing
        .into_iter()
        .take(args.limit)
        .map(|(node, edge_count)| MissingFactsEntry {
            node_type: node.r#type.clone(),
            id: node.id.clone(),
            name: node.name.clone(),
            edge_count,
        })
        .collect();
    serde_json::to_value(MissingFactsResponse { total, nodes }).unwrap_or_default()
}

pub fn render_missing_facts_json(graph: &GraphFile, args: &MissingFactsArgs) -> String {
    serde_json::to_string_pretty(&missing_facts_value(graph, args))
        .unwrap_or_else(|_| "{}".to_owned())
}

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateCandidate {
    pub node_type: String,
    pub left_id: String,
    pub right_id: String,
    pub left_name: String,
    pub right_name: String,
    pub similarity: f64,
}

/// Detect likely duplicate nodes in stable priority order.
pub fn duplicate_candidates(
    graph: &GraphFile,
    node_types: &[String],
    include_features: bool,
    threshold: f64,
) -> Vec<DuplicateCandidate> {
    let nodes = filtered_nodes(graph, node_types, include_features);
    let mut by_type = BTreeMap::<String, Vec<&Node>>::new();
    for node in nodes {
        by_type.entry(node.r#type.clone()).or_default().push(node);
    }

    let mut candidates = Vec::new();
    for (node_type, nodes) in by_type {
        for (idx, left) in nodes.iter().enumerate() {
            let left_name = left.name.to_lowercase();
            for right in nodes.iter().skip(idx + 1) {
                let right_name = right.name.to_lowercase();
                let similarity = normalized_levenshtein(&left_name, &right_name);
                if left_name.contains(&right_name)
                    || right_name.contains(&left_name)
                    || similarity >= threshold
                {
                    candidates.push(DuplicateCandidate {
                        node_type: node_type.clone(),
                        left_id: left.id.clone(),
                        right_id: right.id.clone(),
                        left_name: left.name.clone(),
                        right_name: right.name.clone(),
                        similarity,
                    });
                }
            }
        }
    }

    candidates.sort_by(|left, right| {
        right
            .similarity
            .total_cmp(&left.similarity)
            .then_with(|| left.left_id.cmp(&right.left_id))
            .then_with(|| left.right_id.cmp(&right.right_id))
    });
    candidates
}

pub fn render_duplicates(graph: &GraphFile, args: &DuplicatesArgs) -> String {
    let candidates = duplicate_candidates(
        graph,
        &args.node_types,
        args.include_features,
        args.threshold,
    );

    let mut lines = vec![format!("= duplicates ({})", candidates.len())];
    for candidate in candidates.into_iter().take(args.limit) {
        lines.push(format!(
            "- {} | {} <-> {} | {:.2} | {} <> {}",
            candidate.node_type,
            candidate.left_id,
            candidate.right_id,
            candidate.similarity,
            candidate.left_name,
            candidate.right_name
        ));
    }
    format!("{}\n", lines.join("\n"))
}

#[derive(Debug, Serialize)]
struct DuplicatesResponse {
    total: usize,
    candidates: Vec<DuplicateCandidate>,
}

pub fn duplicates_value(graph: &GraphFile, args: &DuplicatesArgs) -> serde_json::Value {
    let candidates = duplicate_candidates(
        graph,
        &args.node_types,
        args.include_features,
        args.threshold,
    );
    let total = candidates.len();
    let candidates = candidates.into_iter().take(args.limit).collect();
    serde_json::to_value(DuplicatesResponse { total, candidates }).unwrap_or_default()
}

pub fn render_duplicates_json(graph: &GraphFile, args: &DuplicatesArgs) -> String {
    serde_json::to_string_pretty(&duplicates_value(graph, args)).unwrap_or_else(|_| "{}".to_owned())
}

#[derive(Debug, Clone, Serialize)]
pub struct EdgeGaps {
    pub datastore_missing_stored_in: Vec<NodeSummary>,
    pub process_missing_incoming: Vec<NodeSummary>,
}

/// Find missing expected edges in stable node-id order.
pub fn edge_gaps(graph: &GraphFile, node_types: &[String], relation: Option<&str>) -> EdgeGaps {
    let nodes = filtered_nodes(graph, node_types, true);
    let mut datastore_gaps = Vec::new();
    let mut process_gaps = Vec::new();

    for node in nodes {
        if node.r#type == "DataStore" {
            let has_stored_in = graph.edges.iter().any(|edge| {
                edge.target_id == node.id && edge.relation == relation.unwrap_or("STORED_IN")
            });
            if !has_stored_in {
                datastore_gaps.push(NodeSummary {
                    node_type: node.r#type.clone(),
                    id: node.id.clone(),
                    name: node.name.clone(),
                });
            }
        }
        if node.r#type == "Process" {
            let has_incoming = graph.edges.iter().any(|edge| {
                edge.target_id == node.id && relation.map(|r| r == edge.relation).unwrap_or(true)
            });
            if !has_incoming {
                process_gaps.push(NodeSummary {
                    node_type: node.r#type.clone(),
                    id: node.id.clone(),
                    name: node.name.clone(),
                });
            }
        }
    }

    datastore_gaps.sort_by(|left, right| left.id.cmp(&right.id));
    process_gaps.sort_by(|left, right| left.id.cmp(&right.id));

    EdgeGaps {
        datastore_missing_stored_in: datastore_gaps,
        process_missing_incoming: process_gaps,
    }
}

pub fn render_edge_gaps(graph: &GraphFile, args: &EdgeGapsArgs) -> String {
    let gaps = edge_gaps(graph, &args.node_types, args.relation.as_deref());
    let mut lines = vec!["= edge-gaps".to_owned()];
    lines.push(format!(
        "datastore-missing-stored-in: {}",
        gaps.datastore_missing_stored_in.len()
    ));
    for node in gaps.datastore_missing_stored_in.iter().take(args.limit) {
        lines.push(format!(
            "- {} | {} | {}",
            node.node_type, node.id, node.name
        ));
    }
    lines.push(format!(
        "process-missing-incoming: {}",
        gaps.process_missing_incoming.len()
    ));
    for node in gaps.process_missing_incoming.iter().take(args.limit) {
        lines.push(format!(
            "- {} | {} | {}",
            node.node_type, node.id, node.name
        ));
    }
    format!("{}\n", lines.join("\n"))
}

#[derive(Debug, Serialize)]
struct EdgeGapsResponse {
    datastore_missing_stored_in: Vec<NodeSummary>,
    process_missing_incoming: Vec<NodeSummary>,
}

pub fn edge_gaps_value(graph: &GraphFile, args: &EdgeGapsArgs) -> serde_json::Value {
    let gaps = edge_gaps(graph, &args.node_types, args.relation.as_deref());
    let datastore_missing_stored_in = gaps
        .datastore_missing_stored_in
        .into_iter()
        .take(args.limit)
        .collect();
    let process_missing_incoming = gaps
        .process_missing_incoming
        .into_iter()
        .take(args.limit)
        .collect();

    serde_json::to_value(EdgeGapsResponse {
        datastore_missing_stored_in,
        process_missing_incoming,
    })
    .unwrap_or_default()
}

pub fn render_edge_gaps_json(graph: &GraphFile, args: &EdgeGapsArgs) -> String {
    serde_json::to_string_pretty(&edge_gaps_value(graph, args)).unwrap_or_else(|_| "{}".to_owned())
}

#[derive(Debug, Serialize)]
pub struct EdgeGapSnapshot {
    pub datastore_candidates: usize,
    pub datastore_missing_stored_in: usize,
    pub process_candidates: usize,
    pub process_missing_incoming: usize,
}

impl EdgeGapSnapshot {
    pub fn total_candidates(&self) -> usize {
        self.datastore_candidates + self.process_candidates
    }

    pub fn total_missing(&self) -> usize {
        self.datastore_missing_stored_in + self.process_missing_incoming
    }
}

#[derive(Debug, Serialize)]
pub struct QualitySnapshot {
    pub total_nodes: usize,
    pub missing_descriptions: usize,
    pub missing_facts: usize,
    pub duplicate_pairs: usize,
    pub edge_gaps: EdgeGapSnapshot,
}

pub fn compute_quality_snapshot(
    graph: &GraphFile,
    include_features: bool,
    duplicate_threshold: f64,
) -> QualitySnapshot {
    let nodes = filtered_nodes(graph, &[], include_features);
    let total_nodes = nodes.len();
    let missing_descriptions = nodes
        .iter()
        .filter(|node| node.properties.description.trim().is_empty())
        .count();
    let missing_facts = nodes
        .iter()
        .filter(|node| node.properties.key_facts.is_empty())
        .count();

    let mut by_type = BTreeMap::<&str, Vec<&Node>>::new();
    for node in &nodes {
        by_type.entry(node.r#type.as_str()).or_default().push(node);
    }

    let mut duplicate_pairs = 0usize;
    for group in by_type.values() {
        for (idx, left) in group.iter().enumerate() {
            let left_name = left.name.to_lowercase();
            for right in group.iter().skip(idx + 1) {
                let right_name = right.name.to_lowercase();
                let similarity = normalized_levenshtein(&left_name, &right_name);
                if left_name.contains(&right_name)
                    || right_name.contains(&left_name)
                    || similarity >= duplicate_threshold
                {
                    duplicate_pairs += 1;
                }
            }
        }
    }

    let mut datastore_candidates = 0usize;
    let mut datastore_missing = 0usize;
    let mut process_candidates = 0usize;
    let mut process_missing = 0usize;

    for node in nodes {
        if node.r#type == "DataStore" {
            datastore_candidates += 1;
            let has_stored_in = graph
                .edges
                .iter()
                .any(|edge| edge.target_id == node.id && edge.relation == "STORED_IN");
            if !has_stored_in {
                datastore_missing += 1;
            }
        }
        if node.r#type == "Process" {
            process_candidates += 1;
            let has_incoming = graph.edges.iter().any(|edge| edge.target_id == node.id);
            if !has_incoming {
                process_missing += 1;
            }
        }
    }

    QualitySnapshot {
        total_nodes,
        missing_descriptions,
        missing_facts,
        duplicate_pairs,
        edge_gaps: EdgeGapSnapshot {
            datastore_candidates,
            datastore_missing_stored_in: datastore_missing,
            process_candidates,
            process_missing_incoming: process_missing,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Edge, EdgeProperties, GraphFile, Node, NodeProperties};

    fn empty_graph() -> GraphFile {
        GraphFile::new("test")
    }

    fn graph_with_nodes() -> GraphFile {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(Node {
            id: "n:1".to_owned(),
            r#type: "Concept".to_owned(),
            name: "Alpha".to_owned(),
            properties: NodeProperties {
                description: "some desc".to_owned(),
                ..NodeProperties::default()
            },
            source_files: vec![],
        });
        graph.nodes.push(Node {
            id: "n:2".to_owned(),
            r#type: "Concept".to_owned(),
            name: "Alpha Clone".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        graph.nodes.push(Node {
            id: "n:3".to_owned(),
            r#type: "DataStore".to_owned(),
            name: "DB".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        graph.nodes.push(Node {
            id: "n:4".to_owned(),
            r#type: "Process".to_owned(),
            name: "Worker".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        graph.edges.push(Edge {
            source_id: "n:1".to_owned(),
            relation: "GRELATES".to_owned(),
            target_id: "n:2".to_owned(),
            properties: EdgeProperties::default(),
        });
        graph
    }

    #[test]
    fn filtered_nodes_excludes_metadata() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(Node {
            id: "^".to_owned(),
            r#type: "^".to_owned(),
            name: "meta".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        let result = filtered_nodes(&graph, &[], false);
        assert!(result.is_empty());
    }

    #[test]
    fn filtered_nodes_filters_by_type() {
        let graph = graph_with_nodes();
        let result = filtered_nodes(&graph, &["DataStore".to_owned()], false);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, "n:3");
    }

    #[test]
    fn render_stats_basic() {
        let graph = graph_with_nodes();
        let args = StatsArgs {
            include_features: false,
            by_type: false,
            by_relation: false,
            show_sources: false,
        };
        let output = render_stats(&graph, &args);
        assert!(output.contains("nodes: 4"));
        assert!(output.contains("edges: 1"));
    }

    #[test]
    fn render_stats_by_type() {
        let graph = graph_with_nodes();
        let args = StatsArgs {
            include_features: false,
            by_type: true,
            by_relation: false,
            show_sources: false,
        };
        let output = render_stats(&graph, &args);
        assert!(output.contains("Concept: 2"));
        assert!(output.contains("DataStore: 1"));
    }

    #[test]
    fn render_duplicates_no_duplicates() {
        let graph = empty_graph();
        let args = DuplicatesArgs {
            node_types: vec![],
            threshold: 0.85,
            limit: 50,
            include_features: false,
            json: false,
        };
        let output = render_duplicates(&graph, &args);
        assert_eq!(output, "= duplicates (0)\n");
    }

    #[test]
    fn render_duplicates_finds_similar_names() {
        let graph = graph_with_nodes();
        let args = DuplicatesArgs {
            node_types: vec![],
            threshold: 0.5,
            limit: 50,
            include_features: false,
            json: false,
        };
        let output = render_duplicates(&graph, &args);
        assert!(output.contains("duplicates ("));
        assert!(output.contains("Alpha"));
    }

    #[test]
    fn render_duplicates_json_no_duplicates() {
        let graph = empty_graph();
        let args = DuplicatesArgs {
            node_types: vec![],
            threshold: 0.85,
            limit: 50,
            include_features: false,
            json: true,
        };
        let output = render_duplicates_json(&graph, &args);
        assert!(output.contains("\"total\": 0"));
    }

    #[test]
    fn render_edge_gaps_detects_datastore_gaps() {
        let graph = graph_with_nodes();
        let args = EdgeGapsArgs {
            node_types: vec![],
            relation: None,
            limit: 50,
            json: false,
        };
        let output = render_edge_gaps(&graph, &args);
        assert!(output.contains("datastore-missing-stored-in: 1"));
        assert!(output.contains("process-missing-incoming: 1"));
    }

    #[test]
    fn render_edge_gaps_none_when_edges_present() {
        let mut graph = graph_with_nodes();
        graph.edges.push(Edge {
            source_id: "n:1".to_owned(),
            relation: "STORED_IN".to_owned(),
            target_id: "n:3".to_owned(),
            properties: EdgeProperties::default(),
        });
        graph.edges.push(Edge {
            source_id: "n:1".to_owned(),
            relation: "GRELATES".to_owned(),
            target_id: "n:4".to_owned(),
            properties: EdgeProperties::default(),
        });
        let args = EdgeGapsArgs {
            node_types: vec![],
            relation: None,
            limit: 50,
            json: false,
        };
        let output = render_edge_gaps(&graph, &args);
        assert!(output.contains("datastore-missing-stored-in: 0"));
        assert!(output.contains("process-missing-incoming: 0"));
    }

    #[test]
    fn edge_counts_tracks_connections() {
        let graph = graph_with_nodes();
        let counts = edge_counts(&graph);
        assert_eq!(*counts.get("n:1").unwrap_or(&0), 1);
        assert_eq!(*counts.get("n:2").unwrap_or(&0), 1);
    }

    #[test]
    fn render_missing_descriptions_lists_nodes_without_desc() {
        let graph = graph_with_nodes();
        let args = MissingDescriptionsArgs {
            limit: 30,
            node_types: vec![],
            include_features: false,
            json: false,
        };
        let output = render_missing_descriptions(&graph, &args);
        assert!(output.contains("n:2"));
        assert!(output.contains("n:3"));
        assert!(!output.contains("n:1"));
    }
}
