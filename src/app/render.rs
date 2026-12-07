//! CLI presentation adapter for typed application results.
//!
//! All data here comes from the typed result; nothing is parsed back out of
//! previously rendered text.

use crate::app::contract::{ApplicationResult, MutationKind, ResultData};
use crate::graph::GraphFile;

pub(crate) fn render_result(graph: Option<&GraphFile>, result: &ApplicationResult) -> String {
    match &result.data {
        ResultData::Find(find) => {
            let graph = graph.expect("find rendering requires the loaded graph");
            if find.json {
                crate::find_render::render_find_json(&find.evaluations, find.debug_score)
            } else if find.full {
                crate::output::render_find_evaluations(
                    graph,
                    &find.evaluations,
                    true,
                    find.debug_score,
                )
            } else {
                crate::output::render_find_adaptive_evaluations(
                    graph,
                    &find.evaluations,
                    find.output_size,
                    find.debug_score,
                )
            }
        }
        ResultData::Get(get) => {
            let graph = graph.expect("get rendering requires the loaded graph");
            if get.json {
                crate::find_render::render_node_json(&get.node)
            } else if get.full {
                crate::output::render_node(graph, &get.node, true)
            } else {
                crate::output::render_node_adaptive(graph, &get.node, get.output_size)
            }
        }
        ResultData::Stats(stats) => crate::analysis::render_stats_snapshot(stats),
        ResultData::Validation(validation) => render_validation(validation),
        ResultData::Mutation(mutation) => render_mutation(mutation),
        ResultData::GraphList(list) => render_graph_list(list),
        ResultData::Text(text) => text.text.clone(),
    }
}

fn render_validation(validation: &crate::app::contract::ValidationResult) -> String {
    crate::format_validation_report(
        &validation.header,
        &validation.report.errors,
        &validation.report.warnings,
        validation.errors_only,
        validation.warnings_only,
        validation.limit,
    )
}

fn render_mutation(mutation: &crate::app::contract::MutationResult) -> String {
    match mutation.operation {
        MutationKind::NodeAdd => {
            let id = mutation.changed_ids.first().cloned().unwrap_or_default();
            format!("+ node {id}\n")
        }
        MutationKind::NodeModify => {
            let id = mutation.changed_ids.first().cloned().unwrap_or_default();
            let mut lines = vec![format!("~ node {id}")];
            lines.extend(mutation.details.iter().cloned());
            format!("{}\n", lines.join("\n"))
        }
        MutationKind::NodeRename => {
            let from = mutation.changed_ids.first().cloned().unwrap_or_default();
            let to = mutation.changed_ids.get(1).cloned().unwrap_or_default();
            format!("~ node {from} -> {to}\n")
        }
        MutationKind::NodeRemove => {
            let id = mutation.changed_ids.first().cloned().unwrap_or_default();
            format!("- node {id} ({} edges removed)\n", mutation.removed_edges)
        }
        MutationKind::EdgeAdd => {
            let source = mutation.changed_ids.first().cloned().unwrap_or_default();
            let relation = mutation.changed_ids.get(1).cloned().unwrap_or_default();
            let target = mutation.changed_ids.get(2).cloned().unwrap_or_default();
            format!("+ edge {source} {relation} {target}\n")
        }
        MutationKind::EdgeAddBatch => {
            let batch = mutation.batch.as_ref();
            let added = batch.map(|batch| batch.added).unwrap_or(0);
            let mut output = format!("+ edges: {added}\n");
            if let Some(batch) = batch {
                if batch.skipped > 0 {
                    output.push_str(&format!("~ skipped: {}\n", batch.skipped));
                }
                if !batch.errors.is_empty() {
                    output.push_str(&format!("! errors: {}\n", batch.errors.len()));
                    for error in batch.errors.iter().take(3) {
                        output.push_str(&format!("  {error}\n"));
                    }
                }
            }
            output
        }
        MutationKind::EdgeRemove => {
            let source = mutation.changed_ids.first().cloned().unwrap_or_default();
            let relation = mutation.changed_ids.get(1).cloned().unwrap_or_default();
            let target = mutation.changed_ids.get(2).cloned().unwrap_or_default();
            format!("- edge {source} {relation} {target}\n")
        }
        MutationKind::NoteAdd => {
            let id = mutation.changed_ids.first().cloned().unwrap_or_default();
            format!("+ note {id}\n")
        }
        MutationKind::NoteRemove => {
            let id = mutation.changed_ids.first().cloned().unwrap_or_default();
            format!("- note {id}\n")
        }
    }
}

fn render_graph_list(list: &crate::app::contract::GraphListResult) -> String {
    if list.json {
        let payload = serde_json::json!({ "graphs": list.graphs });
        return serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
    }
    let mut lines = vec![format!("= graphs ({})", list.graphs.len())];
    for entry in &list.graphs {
        if list.full {
            lines.push(format!("- {} | {}", entry.name, entry.path));
        } else {
            lines.push(format!("- {}", entry.name));
        }
    }
    format!("{}\n", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::contract::{
        CommandId, CommitOutcome, FindHit, FindQueryResult, FindResult, GraphListEntry,
        GraphListResult, MutationResult, ResultData, Scope, ValidationResult,
    };
    use crate::graph::GraphFile;
    use crate::validate::{
        ValidationIssue, ValidationIssueKind, ValidationReport, ValidationSeverity,
    };

    #[test]
    fn renders_stats_from_typed_snapshot() {
        let result = ApplicationResult::new(
            CommandId::Stats,
            Scope::graph("g"),
            ResultData::Stats(crate::analysis::StatsSnapshot {
                nodes: 2,
                edges: 1,
                by_type: None,
                by_relation: None,
                sources: None,
            }),
        );
        assert_eq!(
            render_result(Some(&GraphFile::new("g")), &result),
            "= stats\nnodes: 2\nedges: 1\n"
        );
    }

    #[test]
    fn renders_validation_from_typed_report() {
        let result = ApplicationResult::new(
            CommandId::Check,
            Scope::graph("g"),
            ResultData::Validation(ValidationResult {
                header: "check".to_owned(),
                report: ValidationReport {
                    errors: vec!["bad".to_owned()],
                    warnings: Vec::new(),
                    issues: vec![ValidationIssue {
                        severity: ValidationSeverity::Error,
                        kind: ValidationIssueKind::InvalidRelation,
                        message: "bad".to_owned(),
                        node_ids: Vec::new(),
                        edge_key: None,
                    }],
                },
                errors_only: false,
                warnings_only: false,
                limit: 50,
            }),
        );
        let rendered = render_result(Some(&GraphFile::new("g")), &result);
        assert!(rendered.contains("status: INVALID"));
        assert!(rendered.contains("- bad"));
    }

    #[test]
    fn renders_mutation_from_changed_ids() {
        let result = ApplicationResult::new(
            CommandId::EdgeAdd,
            Scope::graph("g"),
            ResultData::Mutation(MutationResult {
                operation: MutationKind::EdgeAdd,
                changed_ids: vec!["a".to_owned(), "HAS".to_owned(), "b".to_owned()],
                removed_edges: 0,
                details: Vec::new(),
                commit: CommitOutcome::committed(),
                batch: None,
            }),
        );
        assert_eq!(
            render_result(Some(&GraphFile::new("g")), &result),
            "+ edge a HAS b\n"
        );
    }

    #[test]
    fn renders_graph_list_from_entries() {
        let result = ApplicationResult::new(
            CommandId::GraphList,
            Scope::global(),
            ResultData::GraphList(GraphListResult {
                graphs: vec![GraphListEntry {
                    name: "main".to_owned(),
                    path: "/tmp/main.kg".to_owned(),
                }],
                full: false,
                json: false,
            }),
        );
        assert_eq!(
            render_result(Some(&GraphFile::new("g")), &result),
            "= graphs (1)\n- main\n"
        );
    }

    #[test]
    fn renders_find_hits_from_evaluations() {
        let result = ApplicationResult::new(
            CommandId::Find,
            Scope::graph("g"),
            ResultData::Find(FindResult {
                queries: vec![FindQueryResult {
                    query: "q".to_owned(),
                    total: 1,
                    shown: 1,
                    nodes: vec![FindHit {
                        id: "concept:a".to_owned(),
                        score: 10,
                    }],
                }],
                evaluations: Vec::new(),
                full: false,
                output_size: None,
                debug_score: false,
                json: false,
            }),
        );
        // Empty evaluations produce an empty rendered section; the MCP path
        // consumes the typed hits above without parsing this text.
        assert_eq!(render_result(Some(&GraphFile::new("g")), &result), "\n");
    }
}
