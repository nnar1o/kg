use std::path::Path;

use crate::app::contract::{AppError, AppResult};
use crate::graph::GraphFile;
use crate::schema::GraphSchema;
use crate::storage::GraphStore;

/// The single mutation boundary.
///
/// Every write path funnels through here so the persisted graph is always the
/// validated final candidate: built-in structural checks first, then the
/// discovered custom schema when one exists. Validation happens before
/// `save_graph`, so an invalid candidate never reaches the storage layer.
pub(crate) fn commit_graph(
    store: &dyn GraphStore,
    path: &Path,
    graph: &mut GraphFile,
    schema: Option<&GraphSchema>,
) -> AppResult<()> {
    graph.refresh_counts();

    let report = crate::validate::validate_candidate(graph);
    if !report.errors.is_empty() {
        return Err(AppError::validation(format!(
            "graph validation failed:\n{}",
            indent(&report.errors)
        )));
    }
    if let Some(schema) = schema {
        let violations = schema.validate_graph(graph);
        if !violations.is_empty() {
            let messages = violations
                .iter()
                .map(|violation| format!("  - {}", violation.message))
                .collect::<Vec<_>>()
                .join("\n");
            return Err(AppError::validation(format!(
                "schema violations:\n{messages}"
            )));
        }
    }

    store
        .save_graph(path, graph)
        .map_err(|error| AppError::io(format!("{error:#}")))
}

fn indent(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| format!("  - {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Node;

    struct PanickingStore;

    impl GraphStore for PanickingStore {
        fn create_graph_path(&self, graph_name: &str) -> std::path::PathBuf {
            std::path::PathBuf::from(graph_name)
        }

        fn create_graph(&self, _graph_name: &str) -> anyhow::Result<std::path::PathBuf> {
            unreachable!("create is not part of the mutation boundary")
        }

        fn resolve_graph_path(&self, _graph: &str) -> anyhow::Result<std::path::PathBuf> {
            unreachable!()
        }

        fn list_graphs(&self) -> anyhow::Result<Vec<(String, std::path::PathBuf)>> {
            unreachable!()
        }

        fn load_graph(&self, _path: &Path) -> anyhow::Result<GraphFile> {
            unreachable!()
        }

        fn save_graph(&self, _path: &Path, _graph: &GraphFile) -> anyhow::Result<()> {
            panic!("an invalid candidate must never reach the store");
        }
    }

    #[test]
    fn invalid_candidate_is_rejected_before_the_store() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(Node {
            id: "concept:broken".to_owned(),
            r#type: "Concept".to_owned(),
            name: "broken".to_owned(),
            properties: Default::default(),
            source_files: vec!["DOC".to_owned()],
        });
        graph.edges.push(crate::graph::Edge {
            source_id: "concept:broken".to_owned(),
            relation: "USES".to_owned(),
            target_id: "concept:missing".to_owned(),
            properties: Default::default(),
        });

        let error = commit_graph(&PanickingStore, Path::new("graph.kg"), &mut graph, None)
            .expect_err("dangling edge must be rejected");

        assert!(error.to_string().contains("edge target missing"));
        assert_eq!(
            error.category,
            crate::app::contract::ErrorCategory::Validation
        );
    }
}
