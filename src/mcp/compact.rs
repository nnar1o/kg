//! Compact, budgeted MCP responses.
//!
//! Every response in compact mode is projected from the same typed
//! `ScriptOutcome` / live reference data the legacy response uses. Rendering
//! never re-executes a command, and authoritative action receipts (commits,
//! mutations and file exports) are never truncated.

use serde::Serialize;
use serde_json::{Value, json};

use crate::app::contract::{
    CommitOutcome, FindResult, GraphListResult, KqlResult, MutationResult, ResultData,
    ReviewResult, SearchResult, TextResult, ValidationResult, Warning,
};
use crate::graph::{Edge, Node};
use crate::kql::KqlResponse;
use crate::mcp::help::HELP_DOMAINS;
use crate::mcp::script::{ScriptOutcome, ScriptStep, StepError, StepKind};

/// Default complete-result budget for `kg` scripts.
pub const DEFAULT_SCRIPT_BUDGET: usize = 4096;
/// Default complete-result budget for `kg_help` and `kg_schema`.
pub const DEFAULT_REFERENCE_BUDGET: usize = 2048;
/// Smallest accepted explicit budget.
pub const MIN_BUDGET: usize = 1024;
/// Largest accepted explicit budget.
pub const MAX_BUDGET: usize = 32768;
/// Maximum non-comment steps accepted before execution in compact mode.
pub const MAX_STEPS: usize = 64;
/// Maximum rows kept from one typed read collection.
pub const MAX_ROWS: usize = 20;

const TEXT_EXCERPT_BYTES: usize = 512;
const DESCRIPTION_EXCERPT_BYTES: usize = 400;
const DEBUG_STRING_BYTES: usize = 120;
const SUMMARY_STRING_BYTES: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseMode {
    Compact,
    Legacy,
}

impl ResponseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Legacy => "legacy",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResponseOptions {
    pub mode: ResponseMode,
    pub budget_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaSection {
    Summary,
    Types,
    Relations,
    EdgeRules,
}

impl SchemaSection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Types => "types",
            Self::Relations => "relations",
            Self::EdgeRules => "edge_rules",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompactResponse {
    pub text: String,
    pub structured: Value,
    pub is_error: bool,
}

/// Parse `response_mode`; compact is the default.
pub fn parse_response_mode(raw: Option<&str>) -> Result<ResponseMode, String> {
    match raw.unwrap_or("compact") {
        "compact" => Ok(ResponseMode::Compact),
        "legacy" => Ok(ResponseMode::Legacy),
        other => Err(format!(
            "invalid response_mode: expected compact or legacy, got {other}"
        )),
    }
}

/// Parse `section` for `kg_schema`; summary is the default.
pub fn parse_schema_section(raw: Option<&str>) -> Result<SchemaSection, String> {
    match raw.unwrap_or("summary") {
        "summary" => Ok(SchemaSection::Summary),
        "types" => Ok(SchemaSection::Types),
        "relations" => Ok(SchemaSection::Relations),
        "edge_rules" => Ok(SchemaSection::EdgeRules),
        other => Err(format!(
            "invalid section: expected summary, types, relations or edge_rules, got {other}"
        )),
    }
}

/// Resolve and validate `response_mode` / `budget_bytes` before execution.
pub fn resolve_options(
    mode_raw: Option<&str>,
    budget_raw: Option<u64>,
    default_budget: usize,
) -> Result<ResponseOptions, String> {
    let mode = parse_response_mode(mode_raw)?;
    if mode == ResponseMode::Legacy && budget_raw.is_some() {
        return Err("budget_bytes cannot be combined with response_mode legacy".to_owned());
    }
    let budget = match budget_raw {
        Some(raw) => usize::try_from(raw)
            .ok()
            .filter(|value| (MIN_BUDGET..=MAX_BUDGET).contains(value))
            .ok_or_else(|| {
                format!("invalid budget_bytes: expected {MIN_BUDGET}..={MAX_BUDGET}, got {raw}")
            })?,
        None => default_budget.clamp(MIN_BUDGET, MAX_BUDGET),
    };
    Ok(ResponseOptions {
        mode,
        budget_bytes: budget,
    })
}

/// Count the non-comment script lines a compact request would execute.
pub fn preflight_step_count(script: &str) -> usize {
    crate::scl::split_script(script)
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .count()
}

/// Reject a compact script before any command runs.
pub fn check_preflight(script: &str) -> Result<(), String> {
    let steps = preflight_step_count(script);
    if steps > MAX_STEPS {
        Err(format!(
            "script has {steps} steps; compact mode accepts at most {MAX_STEPS}. Split the script or request response_mode legacy"
        ))
    } else {
        Ok(())
    }
}

/// Serialized size of the complete `CallToolResult` (content + structured
/// content + isError), excluding the JSON-RPC envelope.
pub fn call_tool_wire_bytes(text: &str, structured: &Value, is_error: bool) -> usize {
    serde_json::to_vec(&json!({
        "content": [{"type": "text", "text": text}],
        "structuredContent": structured,
        "isError": is_error,
    }))
    .map(|bytes| bytes.len())
    .unwrap_or(usize::MAX)
}

struct WorkingStep {
    index: usize,
    kind: StepKind,
    status: &'static str,
    ok: bool,
    graph: Option<String>,
    data: Option<Value>,
    data_omitted: bool,
    error: Option<StepError>,
    warnings: Vec<Warning>,
    commit: Option<CommitOutcome>,
    debug: Option<Value>,
    mandatory: bool,
}

/// Project one executed step. Optional read payloads start omitted and are
/// added back greedily only while the complete response fits the budget.
pub fn render_script(outcome: &ScriptOutcome, budget: usize) -> CompactResponse {
    let mut steps: Vec<WorkingStep> = outcome.steps.iter().map(project_step).collect();
    let projected: Vec<Option<Value>> = steps.iter().map(|step| step.data.clone()).collect();

    let full = build_script_response(&steps, outcome.has_errors, budget, false);
    if call_tool_wire_bytes(&full.text, &full.structured, full.is_error) <= budget {
        return full;
    }

    for step in &mut steps {
        if !step.mandatory {
            step.data = None;
            step.data_omitted = true;
        }
    }

    for index in 0..steps.len() {
        if steps[index].mandatory || projected[index].is_none() {
            continue;
        }
        steps[index].data = projected[index].clone();
        steps[index].data_omitted = false;
        let candidate = build_script_response(&steps, outcome.has_errors, budget, false);
        if call_tool_wire_bytes(&candidate.text, &candidate.structured, candidate.is_error) > budget
        {
            steps[index].data = None;
            steps[index].data_omitted = true;
        }
    }

    let has_mandatory = steps.iter().any(|step| step.mandatory);
    let delivered = steps.iter().filter(|step| step.data.is_some()).count();
    let had_data = projected.iter().filter(|data| data.is_some()).count();
    if !has_mandatory && delivered == 0 && had_data > 0 {
        let failed_steps = outcome.steps.iter().filter(|step| !step.ok).count();
        let first_error = outcome
            .steps
            .iter()
            .find_map(|step| step.error.as_ref().map(|error| error.code.clone()));
        return budget_too_small(outcome.steps.len(), failed_steps, first_error, budget);
    }

    let response = build_script_response(&steps, outcome.has_errors, budget, false);
    if call_tool_wire_bytes(&response.text, &response.structured, response.is_error) <= budget {
        return response;
    }

    if has_mandatory {
        return build_script_response(&steps, outcome.has_errors, budget, true);
    }

    let total_steps = outcome.steps.len();
    let failed_steps = outcome.steps.iter().filter(|step| !step.ok).count();
    let first_error = outcome
        .steps
        .iter()
        .find_map(|step| step.error.as_ref().map(|error| error.code.clone()));
    budget_too_small(total_steps, failed_steps, first_error, budget)
}

fn build_script_response(
    steps: &[WorkingStep],
    has_errors: bool,
    budget: usize,
    overflow: bool,
) -> CompactResponse {
    let text = render_script_text(steps, overflow, budget);
    let failed_steps = steps.iter().filter(|step| !step.ok).count();
    let omitted_steps = steps.iter().filter(|step| step.data_omitted).count();
    let mut structured = json!({
        "mode": "compact",
        "budget_bytes": budget,
        "steps": steps.iter().map(step_json).collect::<Vec<_>>(),
        "total_steps": steps.len(),
        "executed_steps": steps.len(),
        "failed_steps": failed_steps,
        "omitted_steps": omitted_steps,
    });
    if overflow {
        structured["budget_exceeded"] = json!(true);
    }
    CompactResponse {
        text,
        structured,
        is_error: has_errors,
    }
}

fn step_json(step: &WorkingStep) -> Value {
    let mut value = serde_json::Map::new();
    value.insert("index".to_owned(), json!(step.index));
    value.insert("kind".to_owned(), json!(kind_name(step.kind)));
    value.insert("status".to_owned(), json!(step.status));
    value.insert("ok".to_owned(), json!(step.ok));
    if let Some(graph) = &step.graph {
        value.insert("graph".to_owned(), json!(graph));
    }
    if let Some(data) = &step.data {
        value.insert("data".to_owned(), data.clone());
    }
    if step.data_omitted {
        value.insert("data_omitted".to_owned(), json!("budget"));
    }
    if let Some(error) = &step.error {
        value.insert(
            "error".to_owned(),
            serde_json::to_value(error).unwrap_or(Value::Null),
        );
    }
    if !step.warnings.is_empty() {
        value.insert("warnings".to_owned(), json!(step.warnings));
    }
    if let Some(commit) = &step.commit {
        value.insert(
            "commit".to_owned(),
            serde_json::to_value(commit).unwrap_or(Value::Null),
        );
    }
    if let Some(debug) = &step.debug {
        value.insert("debug".to_owned(), debug.clone());
    }
    Value::Object(value)
}

fn render_script_text(steps: &[WorkingStep], overflow: bool, budget: usize) -> String {
    let mut lines: Vec<String> = steps.iter().map(step_summary).collect();
    if overflow {
        lines.push(format!(
            "budget_exceeded: required receipts exceed {budget} bytes; all receipts kept, nothing is retried"
        ));
    }
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

fn step_summary(step: &WorkingStep) -> String {
    let tag = format!(
        "[{}] {}",
        step.index + 1,
        if step.ok { "ok" } else { "error" }
    );
    if let Some(error) = &step.error {
        let detail = bounded_excerpt(
            &format!("{}: {}", error.code, error.message),
            SUMMARY_STRING_BYTES,
        )
        .0;
        return format!("{tag} {}: {detail}", kind_name(step.kind));
    }
    let Some(data) = &step.data else {
        if step.data_omitted {
            return format!("{tag} {}: data omitted (budget)", kind_name(step.kind));
        }
        return format!("{tag} {}", kind_name(step.kind));
    };
    let kind = data["kind"].as_str().unwrap_or(kind_name(step.kind));
    let summary = match kind {
        "find" => with_omitted(find_summary(data), data),
        "get" => {
            let node = &data["node"];
            let mut summary = format!(
                "get {} ({})",
                node["id"].as_str().unwrap_or("?"),
                node["name"].as_str().unwrap_or("?")
            );
            let facts: Vec<&str> = node["key_facts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .take(3)
                .collect();
            if !facts.is_empty() {
                summary.push_str(": ");
                summary.push_str(&facts.join("; "));
            }
            bounded_excerpt(&summary, SUMMARY_STRING_BYTES).0
        }
        "stats" => format!(
            "stats {} nodes, {} edges",
            count(data, "nodes"),
            count(data, "edges")
        ),
        "validation" => format!(
            "validation {} errors, {} warnings",
            count(data, "errors_total"),
            count(data, "warnings_total")
        ),
        "mutation" => mutation_summary(data),
        "graph_list" => with_omitted(
            format!(
                "graphs {}/{}",
                count(data, "returned"),
                count(data, "total")
            ),
            data,
        ),
        "review" => with_omitted(
            format!(
                "review {}/{} findings",
                count(data, "findings_returned"),
                count(data, "total_findings")
            ),
            data,
        ),
        "kql" => with_omitted(
            format!(
                "kql {} {}/{}",
                data["variant"].as_str().unwrap_or("result"),
                count(data, "returned"),
                count(data, "total")
            ),
            data,
        ),
        "vector_find" => with_omitted(
            format!(
                "vectors {}/{}",
                count(data, "returned"),
                count(data, "total")
            ),
            data,
        ),
        "machine" => "machine result".to_owned(),
        "search" => with_omitted(
            format!(
                "search {}/{} hits",
                count(data, "returned"),
                count(data, "total")
            ),
            data,
        ),
        "text" => text_summary(data),
        _ => kind.to_owned(),
    };
    format!("{tag} {kind}: {summary}")
}

fn find_summary(data: &Value) -> String {
    let mut summary = format!(
        "find {}/{} rows",
        count(data, "returned"),
        count(data, "total")
    );
    let ids: Vec<&str> = data["queries"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|query| query["nodes"].as_array().into_iter().flatten())
        .filter_map(|node| node["id"].as_str())
        .take(3)
        .collect();
    if !ids.is_empty() {
        summary.push_str(": ");
        summary.push_str(&ids.join(", "));
    }
    bounded_excerpt(&summary, SUMMARY_STRING_BYTES).0
}

fn mutation_summary(data: &Value) -> String {
    let operation = data["operation"].as_str().unwrap_or("mutation");
    let status = data["commit"]["status"].as_str().unwrap_or("unknown");
    let changed = data["changed_ids"]
        .as_array()
        .map(|ids| ids.len())
        .unwrap_or(0);
    let warnings = data["commit"]["warnings"]
        .as_array()
        .map(|warnings| warnings.len())
        .unwrap_or(0);
    let mut summary = format!("{operation} commit={status} changed={changed}");
    if warnings > 0 {
        summary.push_str(&format!(" warnings={warnings}"));
    }
    if let Some(target) = data["target"].as_str() {
        summary.push_str(&format!(" target={target}"));
    }
    summary
}

fn text_summary(data: &Value) -> String {
    if let Some(text) = data["text"].as_str() {
        return format!("{} bytes", text.len());
    }
    let original = count(data, "original_bytes");
    if data["truncated"].as_bool().unwrap_or(false) {
        format!("excerpt of {original} bytes")
    } else {
        format!("{original} bytes")
    }
}

fn with_omitted(mut summary: String, data: &Value) -> String {
    let omitted = count(data, "omitted");
    if omitted > 0 {
        summary.push_str(&format!(" (+{omitted} omitted)"));
    }
    summary
}

fn count(data: &Value, key: &str) -> usize {
    data[key].as_u64().unwrap_or(0) as usize
}

fn kind_name(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Kg => "kg",
        StepKind::SclDirective => "scl_directive",
        StepKind::SclHelp => "scl_help",
        StepKind::SclListTypes => "scl_list_types",
        StepKind::SclListRelations => "scl_list_relations",
        StepKind::SclListGraphs => "scl_list_graphs",
        StepKind::SclListNodes => "scl_list_nodes",
        StepKind::SclListEdges => "scl_list_edges",
        StepKind::Validation => "validation",
        StepKind::Scl => "scl",
    }
}

fn project_step(step: &ScriptStep) -> WorkingStep {
    let mandatory = step.commit.is_some()
        || matches!(step.data, Some(ResultData::Mutation(_)))
        || step.error.is_some()
        || step.command_id.as_deref().is_some_and(is_file_export);
    WorkingStep {
        index: step.index,
        kind: step.kind,
        status: if step.ok { "ok" } else { "error" },
        ok: step.ok,
        graph: step.graph.clone(),
        data: step.data.as_ref().map(|data| project_data(data, mandatory)),
        data_omitted: false,
        error: step.error.clone(),
        warnings: step.warnings.clone(),
        commit: step.commit.clone(),
        debug: step.debug.as_ref().map(bound_debug),
        mandatory,
    }
}

fn is_file_export(command: &str) -> bool {
    matches!(
        command,
        "export-html"
            | "export-json"
            | "export-dot"
            | "export-mermaid"
            | "export-graphml"
            | "export-md"
            | "split"
            | "as-of"
    )
}

fn project_data(data: &ResultData, mandatory: bool) -> Value {
    match data {
        ResultData::Find(result) => project_find(result),
        ResultData::Get(result) => json!({
            "kind": "get",
            "node": compact_node(&result.node),
        }),
        ResultData::Stats(stats) => with_kind("stats", stats),
        ResultData::Validation(result) => project_validation(result),
        ResultData::Mutation(result) => project_mutation(result),
        ResultData::GraphList(result) => project_graph_list(result),
        ResultData::Review(result) => project_review(result),
        ResultData::Kql(result) => project_kql(result),
        ResultData::VectorFind(result) => {
            let total = result.results.len();
            let returned = total.min(MAX_ROWS);
            json!({
                "kind": "vector_find",
                "results": result.results.iter().take(MAX_ROWS).collect::<Vec<_>>(),
                "total": total,
                "returned": returned,
                "omitted": total - returned,
                "truncated": returned < total,
            })
        }
        ResultData::Machine(result) => json!({
            "kind": "machine",
            "value": result.value,
        }),
        ResultData::Search(result) => project_search(result),
        ResultData::Text(result) => project_text(result, mandatory),
    }
}

fn with_kind(kind: &str, value: &impl Serialize) -> Value {
    let mut serialized = serde_json::to_value(value).unwrap_or(Value::Null);
    if let Value::Object(object) = &mut serialized {
        object.insert("kind".to_owned(), Value::String(kind.to_owned()));
    }
    serialized
}

fn project_find(result: &FindResult) -> Value {
    let mut remaining = MAX_ROWS;
    let mut total = 0usize;
    let mut returned = 0usize;
    let mut omitted = 0usize;
    let queries: Vec<Value> = result
        .queries
        .iter()
        .map(|query| {
            total += query.total.max(query.nodes.len());
            let take = remaining.min(query.nodes.len());
            remaining -= take;
            returned += take;
            let query_omitted = query.total.max(query.nodes.len()) - take;
            omitted += query_omitted;
            json!({
                "query": query.query,
                "total": query.total,
                "shown": query.shown,
                "returned": take,
                "omitted": query_omitted,
                "nodes": query.nodes.iter().take(take).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "kind": "find",
        "queries": queries,
        "total": total,
        "returned": returned,
        "omitted": omitted,
        "truncated": omitted > 0,
    })
}

fn compact_node(node: &Node) -> Value {
    let (description, description_truncated) =
        bounded_excerpt(&node.properties.description, DESCRIPTION_EXCERPT_BYTES);
    let facts = &node.properties.key_facts;
    let aliases = &node.properties.alias;
    let sources = &node.source_files;
    json!({
        "id": node.id,
        "type": node.r#type,
        "name": node.name,
        "description": description,
        "description_truncated": description_truncated,
        "domain_area": node.properties.domain_area,
        "provenance": node.properties.provenance,
        "confidence": node.properties.confidence,
        "importance": node.properties.importance,
        "key_facts": facts.iter().take(5).collect::<Vec<_>>(),
        "key_facts_omitted": facts.len().saturating_sub(5),
        "alias": aliases.iter().take(5).collect::<Vec<_>>(),
        "alias_omitted": aliases.len().saturating_sub(5),
        "source_files": sources.iter().take(5).collect::<Vec<_>>(),
        "source_files_omitted": sources.len().saturating_sub(5),
    })
}

fn project_validation(result: &ValidationResult) -> Value {
    let errors = &result.report.errors;
    let warnings = &result.report.warnings;
    let issues = &result.report.issues;
    json!({
        "kind": "validation",
        "header": result.header,
        "errors_total": errors.len(),
        "errors": errors.iter().take(MAX_ROWS).collect::<Vec<_>>(),
        "warnings_total": warnings.len(),
        "warnings": warnings.iter().take(MAX_ROWS).collect::<Vec<_>>(),
        "issues_total": issues.len(),
        "issues": issues.iter().take(MAX_ROWS).collect::<Vec<_>>(),
        "omitted": errors.len().saturating_sub(MAX_ROWS)
            + warnings.len().saturating_sub(MAX_ROWS)
            + issues.len().saturating_sub(MAX_ROWS),
    })
}

fn project_mutation(result: &MutationResult) -> Value {
    with_kind("mutation", result)
}

fn project_graph_list(result: &GraphListResult) -> Value {
    let total = result.graphs.len();
    let returned = total.min(MAX_ROWS);
    json!({
        "kind": "graph_list",
        "graphs": result.graphs.iter().take(MAX_ROWS).collect::<Vec<_>>(),
        "warnings": result.warnings,
        "warnings_total": result.warnings.len(),
        "skipped": result.skipped,
        "total": total,
        "returned": returned,
        "omitted": total - returned,
        "truncated": returned < total,
    })
}

fn project_review(result: &ReviewResult) -> Value {
    let report = &result.report;
    let total = report.findings.len();
    let returned = total.min(MAX_ROWS);
    let omitted = report.total_findings.saturating_sub(returned);
    json!({
        "kind": "review",
        "graph": report.graph,
        "as_of": report.as_of,
        "total_findings": report.total_findings,
        "shown": report.shown,
        "counts_by_code": report.counts_by_code,
        "findings": report.findings.iter().take(MAX_ROWS).collect::<Vec<_>>(),
        "findings_returned": returned,
        "findings_omitted": omitted,
        "truncated": omitted > 0,
    })
}

fn compact_node_ref(node: &Node) -> Value {
    json!({
        "id": node.id,
        "type": node.r#type,
        "name": node.name,
    })
}

fn compact_edge_ref(edge: &Edge) -> Value {
    json!({
        "source_id": edge.source_id,
        "relation": edge.relation,
        "target_id": edge.target_id,
    })
}

fn compact_note_ref(note: &crate::graph::Note) -> Value {
    let (body, body_truncated) = bounded_excerpt(&note.body, 120);
    json!({
        "id": note.id,
        "node_id": note.node_id,
        "body": body,
        "body_truncated": body_truncated,
        "tags": note.tags,
    })
}

fn project_kql(result: &KqlResult) -> Value {
    match &result.response {
        KqlResponse::Nodes { nodes, total } => {
            let returned = nodes.len().min(MAX_ROWS);
            json!({
                "kind": "kql",
                "variant": "nodes",
                "nodes": nodes.iter().take(MAX_ROWS).map(compact_node_ref).collect::<Vec<_>>(),
                "total": total,
                "returned": returned,
                "omitted": total.saturating_sub(returned),
                "truncated": returned < *total,
            })
        }
        KqlResponse::Edges { edges, total } => {
            let returned = edges.len().min(MAX_ROWS);
            json!({
                "kind": "kql",
                "variant": "edges",
                "edges": edges.iter().take(MAX_ROWS).map(compact_edge_ref).collect::<Vec<_>>(),
                "total": total,
                "returned": returned,
                "omitted": total.saturating_sub(returned),
                "truncated": returned < *total,
            })
        }
        KqlResponse::Notes { notes, total } => {
            let returned = notes.len().min(MAX_ROWS);
            json!({
                "kind": "kql",
                "variant": "notes",
                "notes": notes.iter().take(MAX_ROWS).map(compact_note_ref).collect::<Vec<_>>(),
                "total": total,
                "returned": returned,
                "omitted": total.saturating_sub(returned),
                "truncated": returned < *total,
            })
        }
        KqlResponse::Neighbors { nodes, distance } => {
            let returned = nodes.len().min(MAX_ROWS);
            json!({
                "kind": "kql",
                "variant": "neighbors",
                "nodes": nodes.iter().take(MAX_ROWS).map(compact_node_ref).collect::<Vec<_>>(),
                "distance": distance,
                "total": nodes.len(),
                "returned": returned,
                "omitted": nodes.len() - returned,
                "truncated": returned < nodes.len(),
            })
        }
        KqlResponse::Path { nodes, length } => {
            let returned = nodes.len().min(MAX_ROWS);
            json!({
                "kind": "kql",
                "variant": "path",
                "nodes": nodes.iter().take(MAX_ROWS).map(compact_node_ref).collect::<Vec<_>>(),
                "length": length,
                "total": nodes.len(),
                "returned": returned,
                "omitted": nodes.len() - returned,
                "truncated": returned < nodes.len(),
            })
        }
        KqlResponse::Aggregate { groups } => {
            let returned = groups.len().min(MAX_ROWS);
            json!({
                "kind": "kql",
                "variant": "aggregate",
                "groups": groups.iter().take(MAX_ROWS).collect::<Vec<_>>(),
                "total": groups.len(),
                "returned": returned,
                "omitted": groups.len() - returned,
                "truncated": returned < groups.len(),
            })
        }
    }
}

fn project_search(result: &SearchResult) -> Value {
    let mut remaining = MAX_ROWS;
    let mut returned = 0usize;
    let total: usize = result
        .response
        .pages
        .iter()
        .map(|page| page.hits.len())
        .sum();
    let pages: Vec<Value> = result
        .response
        .pages
        .iter()
        .map(|page| {
            let take = remaining.min(page.hits.len());
            remaining -= take;
            returned += take;
            json!({
                "query": page.query,
                "matched_total": page.matched_total,
                "total": page.total,
                "returned": take,
                "offset": page.offset,
                "omitted": page.hits.len() - take,
                "hits": page.hits.iter().take(take).collect::<Vec<_>>(),
                "groups": page.groups,
                "weights": page.weights,
            })
        })
        .collect();
    json!({
        "kind": "search",
        "snapshot": result.response.snapshot,
        "pages": pages,
        "warnings": result.response.warnings,
        "total": total,
        "returned": returned,
        "omitted": total - returned,
        "truncated": returned < total,
    })
}

fn project_text(result: &TextResult, mandatory: bool) -> Value {
    if mandatory {
        return json!({
            "kind": "text",
            "text": result.text,
            "original_bytes": result.text.len(),
        });
    }
    let (excerpt, truncated) = bounded_excerpt(&result.text, TEXT_EXCERPT_BYTES);
    json!({
        "kind": "text",
        "excerpt": excerpt,
        "original_bytes": result.text.len(),
        "truncated": truncated,
        "full_reference": {"response_mode": "legacy"},
    })
}

fn bound_debug(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(bounded_excerpt(text, DEBUG_STRING_BYTES).0),
        Value::Array(items) => Value::Array(items.iter().take(5).map(bound_debug).collect()),
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, value)| (key.clone(), bound_debug(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn budget_too_small(
    total_steps: usize,
    failed_steps: usize,
    first_error_code: Option<String>,
    budget: usize,
) -> CompactResponse {
    let error = first_error_code.as_deref().unwrap_or("none");
    let text = format!(
        "response_budget_too_small: {total_steps} step(s), {failed_steps} failed, first_error_code={error}; split the script or raise budget_bytes ({MIN_BUDGET}..={MAX_BUDGET}, current {budget}).\n"
    );
    let structured = json!({
        "mode": "compact",
        "budget_bytes": budget,
        "error": {
            "code": "response_budget_too_small",
            "message": "read-only metadata does not fit the response budget",
            "executed_steps": total_steps,
            "failed_steps": failed_steps,
            "first_error_code": first_error_code,
            "recovery": {
                "action": "split_script_or_increase_budget",
                "min_budget_bytes": MIN_BUDGET,
                "max_budget_bytes": MAX_BUDGET,
            },
        },
    });
    CompactResponse {
        text,
        structured,
        is_error: true,
    }
}

/// Compact help: one concise, domain-specific synopsis plus a pointer to the
/// unchanged full manual through explicit legacy mode.
pub fn compact_help(domain: &str, budget: usize) -> CompactResponse {
    let Some(synopsis) = crate::mcp::help::help_synopsis(domain) else {
        let text = format!(
            "invalid_argument: unknown help domain '{domain}'. Available: {}.\n",
            HELP_DOMAINS.join(", ")
        );
        return CompactResponse {
            text,
            structured: json!({
                "mode": "compact",
                "budget_bytes": budget,
                "domain": domain,
                "available_domains": HELP_DOMAINS,
                "error": {
                    "code": "invalid_argument",
                    "message": format!("unknown help domain '{domain}'"),
                    "recovery": {
                        "action": "correct_arguments",
                        "available_domains": HELP_DOMAINS,
                    },
                },
            }),
            is_error: true,
        };
    };

    let full_text =
        format!("{synopsis}\nFull manual: kg_help domain=\"{domain}\" response_mode=\"legacy\".\n");
    let mut structured = json!({
        "mode": "compact",
        "budget_bytes": budget,
        "domain": domain,
        "available_domains": HELP_DOMAINS,
        "compact": true,
        "full_reference": {"tool": "kg_help", "args": {"domain": domain}, "response_mode": "legacy"},
    });
    if call_tool_wire_bytes(&full_text, &structured, false) <= budget {
        return CompactResponse {
            text: full_text,
            structured,
            is_error: false,
        };
    }

    structured["truncated"] = json!(true);
    let fixed = call_tool_wire_bytes("", &structured, false);
    let available = budget.saturating_sub(fixed + 16);
    let text = if available >= 16 {
        bounded_excerpt(&full_text, available).0
    } else {
        String::new()
    };
    CompactResponse {
        text,
        structured,
        is_error: false,
    }
}

/// Compact schema. `summary` never includes the edge-rule matrix; typed
/// sections return complete entries and either keep an entry whole or omit it
/// with a truthful count.
pub fn compact_schema(section: SchemaSection, budget: usize) -> CompactResponse {
    match section {
        SchemaSection::Summary => schema_summary(budget),
        SchemaSection::Types => {
            let entries: Vec<Value> = crate::VALID_TYPES
                .iter()
                .map(|node_type| {
                    let prefix = crate::TYPE_TO_PREFIX
                        .iter()
                        .find(|(candidate, _)| candidate == node_type)
                        .map(|(_, prefix)| json!(prefix))
                        .unwrap_or(Value::Null);
                    json!({"type": node_type, "prefix": prefix})
                })
                .collect();
            packed_entries("types", entries, budget)
        }
        SchemaSection::Relations => {
            let entries: Vec<Value> = crate::VALID_RELATIONS
                .iter()
                .map(|relation| {
                    let rule = crate::EDGE_TYPE_RULES
                        .iter()
                        .find(|(candidate, _, _)| candidate == relation);
                    let sources = rule
                        .map(|(_, sources, _)| json!(sources))
                        .unwrap_or(json!([]));
                    let targets = rule
                        .map(|(_, _, targets)| json!(targets))
                        .unwrap_or(json!([]));
                    json!({
                        "relation": relation,
                        "valid_source_types": sources,
                        "valid_target_types": targets,
                    })
                })
                .collect();
            packed_entries("relations", entries, budget)
        }
        SchemaSection::EdgeRules => {
            let entries: Vec<Value> = crate::EDGE_TYPE_RULES
                .iter()
                .map(|(relation, sources, targets)| {
                    json!({
                        "relation": relation,
                        "valid_source_types": sources,
                        "valid_target_types": targets,
                    })
                })
                .collect();
            packed_entries("edge_rules", entries, budget)
        }
    }
}

fn schema_summary(budget: usize) -> CompactResponse {
    let full = summary_response(
        crate::VALID_TYPES,
        crate::VALID_RELATIONS,
        true,
        false,
        budget,
    );
    if call_tool_wire_bytes(&full.text, &full.structured, full.is_error) <= budget {
        return full;
    }
    let without_prefix = summary_response(
        crate::VALID_TYPES,
        crate::VALID_RELATIONS,
        false,
        false,
        budget,
    );
    if call_tool_wire_bytes(
        &without_prefix.text,
        &without_prefix.structured,
        without_prefix.is_error,
    ) <= budget
    {
        return without_prefix;
    }

    let mut relation_keep = crate::VALID_RELATIONS.len();
    while relation_keep > 0 {
        relation_keep -= 1;
        let response = summary_response(
            crate::VALID_TYPES,
            &crate::VALID_RELATIONS[..relation_keep],
            false,
            true,
            budget,
        );
        if call_tool_wire_bytes(&response.text, &response.structured, response.is_error) <= budget {
            return response;
        }
    }

    let mut type_keep = crate::VALID_TYPES.len();
    while type_keep > 0 {
        type_keep -= 1;
        let response = summary_response(&crate::VALID_TYPES[..type_keep], &[], false, true, budget);
        if call_tool_wire_bytes(&response.text, &response.structured, response.is_error) <= budget {
            return response;
        }
    }

    summary_response(&[], &[], false, true, budget)
}

fn summary_response(
    types: &[&str],
    relations: &[&str],
    include_prefix: bool,
    truncated: bool,
    budget: usize,
) -> CompactResponse {
    let prefix_object: Value = if include_prefix {
        Value::Object(
            crate::TYPE_TO_PREFIX
                .iter()
                .map(|(node_type, prefix)| ((*node_type).to_owned(), json!(prefix)))
                .collect(),
        )
    } else {
        Value::Null
    };
    let mut structured = json!({
        "mode": "compact",
        "budget_bytes": budget,
        "section": "summary",
        "valid_node_types": types,
        "valid_relations": relations,
        "type_to_prefix": prefix_object,
        "valid_node_types_total": crate::VALID_TYPES.len(),
        "valid_relations_total": crate::VALID_RELATIONS.len(),
        "sections": ["summary", "types", "relations", "edge_rules"],
        "full_reference": {"tool": "kg_schema", "response_mode": "legacy"},
    });
    let omitted_types = crate::VALID_TYPES.len().saturating_sub(types.len());
    let omitted_relations = crate::VALID_RELATIONS.len().saturating_sub(relations.len());
    let omitted_prefix = if include_prefix {
        0
    } else {
        crate::TYPE_TO_PREFIX.len()
    };
    if truncated || omitted_types > 0 || omitted_relations > 0 || omitted_prefix > 0 {
        structured["omitted"] = json!({
            "valid_node_types": omitted_types,
            "valid_relations": omitted_relations,
            "type_to_prefix": omitted_prefix,
        });
    }

    let mut text = format!(
        "Node types: {}\nRelations: {}",
        types.join(", "),
        relations.join(", ")
    );
    if include_prefix {
        text.push_str("\nID prefixes: ");
        text.push_str(
            &crate::TYPE_TO_PREFIX
                .iter()
                .map(|(node_type, prefix)| format!("{node_type}={prefix}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    text.push_str("\nSections: summary, types, relations, edge_rules");
    text.push_str("\nFull live reference: kg_schema response_mode=\"legacy\".");
    if omitted_types > 0 || omitted_relations > 0 || omitted_prefix > 0 {
        text.push_str(&format!(
            "\nOmitted: {omitted_types} node types, {omitted_relations} relations, {omitted_prefix} prefixes."
        ));
    }
    text.push('\n');

    CompactResponse {
        text,
        structured,
        is_error: false,
    }
}

fn packed_entries(section: &str, entries: Vec<Value>, budget: usize) -> CompactResponse {
    let total = entries.len();
    let mut response = None;
    for keep in (0..=total).rev() {
        let omitted = total - keep;
        let structured = json!({
            "mode": "compact",
            "budget_bytes": budget,
            "section": section,
            "entries": &entries[..keep],
            "total": total,
            "returned": keep,
            "omitted": omitted,
            "truncated": omitted > 0,
            "full_reference": {"tool": "kg_schema", "args": {"section": section}, "response_mode": "legacy"},
        });
        let text = format!(
            "Schema {section}: {keep}/{total} complete entries.\nFull live reference: kg_schema section=\"{section}\" response_mode=\"legacy\".\n"
        );
        let candidate = CompactResponse {
            text,
            structured,
            is_error: false,
        };
        if call_tool_wire_bytes(&candidate.text, &candidate.structured, false) <= budget {
            return candidate;
        }
        response = Some(candidate);
    }
    response.unwrap_or_else(|| CompactResponse {
        text: String::new(),
        structured: json!({"mode": "compact", "section": section}),
        is_error: false,
    })
}

/// UTF-8-safe byte-bounded excerpt.
fn bounded_excerpt(value: &str, max_bytes: usize) -> (String, bool) {
    if value.len() <= max_bytes {
        return (value.to_owned(), false);
    }
    let mut end = max_bytes.saturating_sub(3);
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    (format!("{}...", &value[..end]), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_mode_defaults_to_compact_and_rejects_unknown_values() {
        assert_eq!(parse_response_mode(None), Ok(ResponseMode::Compact));
        assert_eq!(
            parse_response_mode(Some("legacy")),
            Ok(ResponseMode::Legacy)
        );
        assert!(parse_response_mode(Some("full")).is_err());
    }

    #[test]
    fn budget_is_bounded_and_legacy_rejects_overrides() {
        assert_eq!(
            resolve_options(None, None, DEFAULT_SCRIPT_BUDGET)
                .expect("defaults")
                .budget_bytes,
            DEFAULT_SCRIPT_BUDGET
        );
        assert!(resolve_options(None, Some(1023), DEFAULT_SCRIPT_BUDGET).is_err());
        assert!(resolve_options(None, Some(32769), DEFAULT_SCRIPT_BUDGET).is_err());
        assert!(resolve_options(Some("legacy"), Some(2048), DEFAULT_REFERENCE_BUDGET).is_err());
    }

    #[test]
    fn preflight_counts_non_comment_lines() {
        let script = "# comment\nfind one\n\nfind two; stats\n";
        assert_eq!(preflight_step_count(script), 3);
        let long = (0..=MAX_STEPS)
            .map(|index| format!("stats {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(check_preflight(&long).is_err());
    }

    #[test]
    fn excerpt_never_splits_a_utf8_character() {
        let value = "задача: ошибка проверки";
        let (excerpt, truncated) = bounded_excerpt(value, 10);
        assert!(truncated);
        assert!(excerpt.is_char_boundary(excerpt.len()));
        assert!(excerpt.ends_with("..."));
    }
}
