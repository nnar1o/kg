use serde::Serialize;

use crate::graph::Node;
use crate::output;

#[derive(Debug, Serialize)]
pub(crate) struct FindQueryResult<'a> {
    query: String,
    count: usize,
    nodes: Vec<ScoredFindNode<'a>>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ScoredFindNode<'a> {
    score: i64,
    node: &'a Node,
    #[serde(skip_serializing_if = "Option::is_none")]
    score_breakdown: Option<ScoredFindBreakdown>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ScoredFindBreakdown {
    raw_relevance: f64,
    normalized_relevance: i64,
    lexical_boost: i64,
    feedback_boost: i64,
    importance_boost: i64,
    authority_raw: i64,
    authority_applied: i64,
    authority_cap: i64,
}

#[derive(Debug, Serialize)]
pub(crate) struct FindResponse<'a> {
    total: usize,
    queries: Vec<FindQueryResult<'a>>,
}

/// Render previously evaluated queries as JSON without searching again.
pub(crate) fn render_find_json(
    evaluations: &[output::FindEvaluation],
    debug_score: bool,
) -> String {
    let mut total = 0usize;
    let mut results = Vec::with_capacity(evaluations.len());
    for evaluation in evaluations {
        total += evaluation.total;
        let nodes = evaluation
            .rows
            .iter()
            .map(|entry| ScoredFindNode {
                score: entry.score,
                node: &entry.node,
                score_breakdown: debug_score.then_some(ScoredFindBreakdown {
                    raw_relevance: entry.breakdown.raw_relevance,
                    normalized_relevance: entry.breakdown.normalized_relevance,
                    lexical_boost: entry.breakdown.lexical_boost,
                    feedback_boost: entry.breakdown.feedback_boost,
                    importance_boost: entry.breakdown.importance_boost,
                    authority_raw: entry.breakdown.authority_raw,
                    authority_applied: entry.breakdown.authority_applied,
                    authority_cap: entry.breakdown.authority_cap,
                }),
            })
            .collect();
        results.push(FindQueryResult {
            query: evaluation.query.clone(),
            count: evaluation.total,
            nodes,
        });
    }
    let payload = FindResponse {
        total,
        queries: results,
    };
    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
}

#[derive(Debug, Serialize)]
pub(crate) struct NodeGetResponse {
    node: Node,
}

pub(crate) fn render_node_json(node: &Node) -> String {
    let payload = NodeGetResponse { node: node.clone() };
    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{GraphFile, NodeProperties};

    fn sample_node(id: &str) -> Node {
        Node {
            id: id.to_owned(),
            r#type: "Concept".to_owned(),
            name: "Test".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        }
    }

    #[test]
    fn render_node_json_includes_id_and_type() {
        let json = render_node_json(&sample_node("concept:test"));
        assert!(json.contains("\"id\": \"concept:test\""));
        assert!(json.contains("\"type\": \"Concept\""));
    }

    #[test]
    fn render_find_json_empty_result() {
        let graph = GraphFile::new("test");
        let evaluation = output::evaluate_find(
            &graph,
            "nonexistent",
            10,
            false,
            false,
            crate::output::FindMode::Fuzzy,
            None,
            None,
        );
        let json = render_find_json(&[evaluation], false);
        assert!(json.contains("\"total\": 0"));
        assert!(json.contains("\"nodes\": []"));
    }

    #[test]
    fn render_find_json_multi_query() {
        let graph = GraphFile::new("test");
        let evaluations = ["a", "b"].map(|query| {
            output::evaluate_find(
                &graph,
                query,
                5,
                false,
                false,
                crate::output::FindMode::Fuzzy,
                None,
                None,
            )
        });
        let json = render_find_json(&evaluations, false);
        assert_eq!(json.matches("\"query\"").count(), 2);
    }
}
