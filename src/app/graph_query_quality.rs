use std::path::Path;

use anyhow::Result;

use crate::analysis::{
    compute_quality_snapshot, compute_stats, render_duplicates, render_duplicates_json,
    render_edge_gaps, render_edge_gaps_json, render_missing_descriptions,
    render_missing_descriptions_json, render_missing_facts, render_missing_facts_json,
};
use crate::app::contract::{
    AppError, AppResult, KqlResult, ResultData, ReviewResult, ValidationResult,
};
use crate::cli::{
    AuditArgs, BaselineArgs, CheckArgs, KqlArgs, QualityCommand, ReviewArgs, StatsArgs,
};
use crate::graph::GraphFile;
use crate::kql;
use crate::review::{ReviewReport, review_graph};
use crate::schema::GraphSchema;

pub(crate) fn execute_stats(graph: &GraphFile, args: &StatsArgs) -> ResultData {
    ResultData::Stats(compute_stats(graph, args))
}

pub(crate) fn execute_check(graph: &GraphFile, cwd: &Path, args: &CheckArgs) -> ResultData {
    ResultData::Validation(ValidationResult {
        header: "check".to_owned(),
        report: crate::validate::validate_graph(graph, cwd, args.deep, args.base_dir.as_deref()),
        errors_only: args.errors_only,
        warnings_only: args.warnings_only,
        limit: args.limit,
    })
}

pub(crate) fn execute_audit(graph: &GraphFile, cwd: &Path, args: &AuditArgs) -> ResultData {
    ResultData::Validation(ValidationResult {
        header: "audit".to_owned(),
        report: crate::validate::validate_graph(graph, cwd, args.deep, args.base_dir.as_deref()),
        errors_only: args.errors_only,
        warnings_only: args.warnings_only,
        limit: args.limit,
    })
}

/// Native typed machine result for a `--json` quality sub-report, or `None`
/// when the command uses the text renderer. Keeps the JSON out of `Text`.
pub(crate) fn execute_quality_typed(
    command: &QualityCommand,
    graph: &GraphFile,
) -> Option<ResultData> {
    let value = match command {
        QualityCommand::MissingDescriptions(args) if args.json => {
            crate::analysis::missing_descriptions_value(graph, args)
        }
        QualityCommand::MissingFacts(args) if args.json => {
            crate::analysis::missing_facts_value(graph, args)
        }
        QualityCommand::Duplicates(args) if args.json => {
            crate::analysis::duplicates_value(graph, args)
        }
        QualityCommand::EdgeGaps(args) if args.json => {
            crate::analysis::edge_gaps_value(graph, args)
        }
        _ => return None,
    };
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned());
    Some(ResultData::Machine(Box::new(
        crate::app::contract::MachineResult {
            value,
            json: true,
            text,
        },
    )))
}

pub(crate) fn execute_quality(
    command: QualityCommand,
    graph: &GraphFile,
    cwd: &Path,
) -> Result<String> {
    let rendered = match command {
        QualityCommand::MissingDescriptions(args) => {
            if args.json {
                render_missing_descriptions_json(graph, &args)
            } else {
                render_missing_descriptions(graph, &args)
            }
        }
        QualityCommand::MissingFacts(args) => {
            if args.json {
                render_missing_facts_json(graph, &args)
            } else {
                render_missing_facts(graph, &args)
            }
        }
        QualityCommand::Duplicates(args) => {
            if args.json {
                render_duplicates_json(graph, &args)
            } else {
                render_duplicates(graph, &args)
            }
        }
        QualityCommand::EdgeGaps(args) => {
            if args.json {
                render_edge_gaps_json(graph, &args)
            } else {
                render_edge_gaps(graph, &args)
            }
        }
        QualityCommand::Review(args) => {
            // Typed review is dispatched in `execute_application`; this is the
            // text-only fallback path and reuses the same report renderer.
            let schema = GraphSchema::discover(cwd)?.map(|(_, schema)| schema);
            let report = review_graph(graph, &args.as_of, args.limit, schema.as_ref())?;
            if args.json {
                render_review_json(&report)
            } else {
                render_review_text(&report)
            }
        }
    };
    Ok(rendered)
}

pub(crate) fn execute_review(
    graph: &GraphFile,
    cwd: &Path,
    args: &ReviewArgs,
) -> AppResult<ResultData> {
    let schema = GraphSchema::discover(cwd)
        .map_err(|error| AppError::validation(format!("{error:#}")))?
        .map(|(_, schema)| schema);
    let report = review_graph(graph, &args.as_of, args.limit, schema.as_ref())
        .map_err(|error| AppError::invalid_argument(format!("{error:#}")))?;
    Ok(ResultData::Review(Box::new(ReviewResult {
        report,
        json: args.json,
    })))
}

pub(crate) fn render_review_json(report: &ReviewReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_owned())
}

pub(crate) fn render_review_text(report: &ReviewReport) -> String {
    let mut lines = vec![
        format!("= review (as_of: {})", report.as_of),
        format!("graph: {}", report.graph),
        format!("total: {}", report.total_findings),
        format!("shown: {}", report.shown),
        "counts:".to_owned(),
    ];
    for (code, count) in &report.counts_by_code {
        lines.push(format!("  {code}: {count}"));
    }
    for finding in &report.findings {
        let mut line = format!(
            "- [{}] {}",
            finding.severity.as_str(),
            finding.code.as_str()
        );
        if !finding.node_ids.is_empty() {
            line.push_str(&format!(" | nodes={}", finding.node_ids.join(",")));
        }
        if !finding.edge_keys.is_empty() {
            line.push_str(&format!(" | edges={}", finding.edge_keys.join(",")));
        }
        line.push_str(&format!(" | evidence={}", finding.evidence.join("; ")));
        line.push_str(&format!(" | question={}", finding.question));
        lines.push(line);
    }
    format!("{}\n", lines.join("\n"))
}

pub(crate) fn execute_missing_descriptions(
    graph: &GraphFile,
    args: &crate::cli::MissingDescriptionsArgs,
) -> String {
    if args.json {
        render_missing_descriptions_json(graph, args)
    } else {
        render_missing_descriptions(graph, args)
    }
}

pub(crate) fn execute_missing_facts(
    graph: &GraphFile,
    args: &crate::cli::MissingFactsArgs,
) -> String {
    if args.json {
        render_missing_facts_json(graph, args)
    } else {
        render_missing_facts(graph, args)
    }
}

pub(crate) fn execute_duplicates(graph: &GraphFile, args: &crate::cli::DuplicatesArgs) -> String {
    if args.json {
        render_duplicates_json(graph, args)
    } else {
        render_duplicates(graph, args)
    }
}

pub(crate) fn execute_edge_gaps(graph: &GraphFile, args: &crate::cli::EdgeGapsArgs) -> String {
    if args.json {
        render_edge_gaps_json(graph, args)
    } else {
        render_edge_gaps(graph, args)
    }
}

pub(crate) fn execute_kql(graph: &GraphFile, args: KqlArgs) -> AppResult<ResultData> {
    let response = kql::query(graph, &args.query)
        .map_err(|error| AppError::invalid_argument(format!("{error:#}")))?;
    Ok(ResultData::Kql(Box::new(KqlResult {
        response,
        query: args.query,
        json: args.json,
    })))
}

/// Execute list command - convenience wrapper around KQL
pub(crate) fn execute_list(graph: &GraphFile, args: &crate::cli::ListArgs) -> Result<String> {
    // Build KQL query from list arguments
    let mut query = String::from("node");

    // Add type filter
    if let Some(ref node_type) = args.r#type
        && !node_type.is_empty()
    {
        query.push_str(&format!(" type={}", node_type));
    }

    // Add since filter (created_at >= date)
    if let Some(ref since) = args.since
        && !since.is_empty()
    {
        query.push_str(&format!(" created_at>={}", since));
    }

    // Add sorting and limit
    query.push_str(" sort=-created_at");
    if let Some(limit) = args.limit {
        query.push_str(&format!(" limit={}", limit));
    } else {
        query.push_str(" limit=50");
    }

    // Execute via KQL
    kql::render_query(graph, &query)
}

pub(crate) fn execute_baseline(
    cwd: &Path,
    graph_name: &str,
    graph: &GraphFile,
    args: &BaselineArgs,
) -> Result<String> {
    let quality = compute_quality_snapshot(graph, args.include_features, 0.85);
    crate::render_baseline_report(cwd, graph_name, graph, &quality, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execute_list_without_filters_returns_nodes() {
        let mut graph = GraphFile::new("test");
        graph.nodes.push(crate::graph::Node {
            id: "concept:first".to_owned(),
            r#type: "Concept".to_owned(),
            name: "First".to_owned(),
            properties: Default::default(),
            source_files: Vec::new(),
        });
        graph.nodes.push(crate::graph::Node {
            id: "concept:second".to_owned(),
            r#type: "Concept".to_owned(),
            name: "Second".to_owned(),
            properties: Default::default(),
            source_files: Vec::new(),
        });

        let args = crate::cli::ListArgs {
            r#type: None,
            since: None,
            limit: Some(10),
            fields: None,
        };
        let rendered = execute_list(&graph, &args).expect("list should succeed");
        assert!(rendered.contains("nodes: 2 (total: 2)"));
        assert!(rendered.contains("# concept:first | First [Concept]"));
        assert!(rendered.contains("# concept:second | Second [Concept]"));
    }
}
