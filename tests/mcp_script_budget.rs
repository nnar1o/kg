//! Bounded compact MCP script responses (sprint-015).
//!
//! Real stdio tests: the default response mode is compact and bounded by
//! `budget_bytes`, while explicit `response_mode: "legacy"` keeps the previous
//! shapes. Mandatory mutation/export receipts, errors and commit states are
//! never omitted; read-only overflow reports an actionable budget error.

mod common;

use std::path::Path;

use common::mcp::{McpClient, create_graph, setup, setup_with_env};
use serde_json::{Value, json};
use tempfile::TempDir;

const GRAPH: &str = include_str!("fixtures/mcp-budget/graph.json");
const GRAPH_NAME: &str = "mcp-budget";
const DEFAULT_BUDGET: usize = 4096;
const REFERENCE_BUDGET: usize = 2048;

fn setup_graph() -> (TempDir, McpClient) {
    let (dir, client) = setup();
    let root = dir.path().join(".kg").join("graphs");
    std::fs::create_dir_all(&root).expect("create graph root");
    std::fs::write(root.join(format!("{GRAPH_NAME}.json")), GRAPH).expect("write fixture");
    (dir, client)
}

fn compact(client: &mut McpClient, script: &str) -> Value {
    client.call_tool("kg", json!({ "graph": GRAPH_NAME, "script": script }))
}

fn compact_with(client: &mut McpClient, script: &str, extra: Value) -> Value {
    let mut args = json!({ "graph": GRAPH_NAME, "script": script });
    if let Some(object) = args.as_object_mut()
        && let Some(extra) = extra.as_object()
    {
        object.extend(extra.clone());
    }
    client.call_tool("kg", args)
}

fn legacy(client: &mut McpClient, script: &str) -> Value {
    client.call_tool(
        "kg",
        json!({ "graph": GRAPH_NAME, "script": script, "response_mode": "legacy" }),
    )
}

fn result_bytes(response: &Value) -> usize {
    serde_json::to_vec(&response["result"])
        .expect("serialize result")
        .len()
}

fn steps(response: &Value) -> &Vec<Value> {
    McpClient::structured_content(response)
        .and_then(|content| content["steps"].as_array())
        .expect("compact steps")
}

fn step_data(response: &Value, index: usize) -> &Value {
    &steps(response)[index]["data"]
}

fn first_step(response: &Value) -> &Value {
    &steps(response)[0]
}

fn node_ids_for(cwd: &Path, graph: &str) -> Vec<String> {
    let root = cwd.join(".kg").join("graphs");
    let kg_path = root.join(format!("{graph}.kg"));
    let path = if kg_path.exists() {
        kg_path
    } else {
        root.join(format!("{graph}.json"))
    };
    common::load_graph(&path)
        .nodes
        .into_iter()
        .map(|node| node.id)
        .collect()
}

fn node_ids(cwd: &Path) -> Vec<String> {
    node_ids_for(cwd, GRAPH_NAME)
}

#[test]
fn compact_default_bounds_large_reads_and_reports_omissions() {
    let (dir, mut client) = setup_graph();
    let scripts = [
        "find budget",
        "find budget --limit 50",
        "find budget --limit 50 --full",
        "kql \"node limit=100\"",
        "kg mcp-budget stats",
    ];
    for script in scripts {
        let response = compact(&mut client, script);
        assert!(
            !McpClient::tool_is_error(&response),
            "{script} failed: {}",
            McpClient::tool_text(&response)
        );
        assert!(
            result_bytes(&response) <= DEFAULT_BUDGET,
            "{script} produced {} bytes",
            result_bytes(&response)
        );
        let text = McpClient::tool_text(&response);
        assert!(!text.contains("> "), "raw command echo: {text}");
        assert!(!text.contains("stdout"), "stdout echo: {text}");
        for step in steps(&response) {
            assert!(
                step.get("command").is_none(),
                "command alias leaked: {step}"
            );
            assert!(step.get("cmd").is_none(), "cmd alias leaked: {step}");
            assert!(step.get("stdout").is_none(), "stdout leaked: {step}");
        }
    }

    let find = compact(&mut client, "find budget --limit 50 --full");
    let data = step_data(&find, 0);
    assert_eq!(data["kind"], "find");
    assert_eq!(data["returned"], 20);
    let total = data["total"].as_u64().expect("total");
    assert!(total >= 31, "{data:#}");
    assert_eq!(data["omitted"], total - 20);
    assert_eq!(data["truncated"], true);

    let kql = compact(&mut client, "kql \"node limit=100\"");
    let data = step_data(&kql, 0);
    assert_eq!(data["kind"], "kql");
    assert_eq!(data["returned"], 20);
    let kql_total = data["total"].as_u64().expect("total");
    assert_eq!(data["omitted"], kql_total - 20, "{data:#}");
    assert_eq!(
        data["nodes"].as_array().expect("nodes").len(),
        20,
        "{data:#}"
    );

    drop(client);
    let ids = node_ids(dir.path());
    assert_eq!(
        ids.iter().filter(|id| !id.starts_with("^:")).count(),
        31,
        "reads must not mutate"
    );
}

#[test]
fn compact_list_and_edge_collections_are_capped() {
    let (_dir, mut client) = setup_graph();
    for index in 0..24 {
        create_graph(&mut client, &format!("budget-graph-{index:02}"));
    }
    let graphs = compact(&mut client, "kg list");
    assert!(!McpClient::tool_is_error(&graphs));
    let data = step_data(&graphs, 0);
    assert_eq!(data["kind"], "graph_list");
    assert_eq!(data["returned"], 20);
    let total = data["total"].as_u64().expect("total");
    assert!(total >= 25, "{data:#}");
    assert_eq!(data["omitted"], total - 20);

    let subgraph = compact(&mut client, "kql \"edge\"");
    assert!(
        !McpClient::tool_is_error(&subgraph),
        "{}",
        McpClient::tool_text(&subgraph)
    );
    let data = step_data(&subgraph, 0);
    assert_eq!(data["kind"], "kql");
    assert_eq!(data["variant"], "edges");
    assert_eq!(data["returned"], 20, "{data:#}");
    assert_eq!(
        data["omitted"],
        data["total"].as_u64().expect("total") - 20,
        "{data:#}"
    );
    assert!(result_bytes(&subgraph) <= DEFAULT_BUDGET);
}

#[test]
fn explicit_legacy_keeps_old_shape_and_is_larger() {
    let (_dir, mut client) = setup_graph();
    let script = "kql \"node limit=100\"";
    let compact_response = compact(&mut client, script);
    let legacy_response = legacy(&mut client, script);
    let compact_bytes = result_bytes(&compact_response);
    let legacy_bytes = result_bytes(&legacy_response);
    assert!(
        compact_bytes <= DEFAULT_BUDGET,
        "compact {compact_bytes} bytes"
    );
    assert!(
        legacy_bytes > DEFAULT_BUDGET,
        "legacy {legacy_bytes} bytes unexpectedly small"
    );
    assert!(legacy_bytes > compact_bytes);

    let step = first_step(&legacy_response);
    assert!(step.get("cmd").is_some());
    assert!(step.get("command").is_some());
    assert!(step.get("stdout").is_some());
    assert!(step.get("command_id").is_none());
    let structured = McpClient::structured_content(&legacy_response).expect("structured");
    assert_eq!(structured["mode"], "best_effort");
    assert!(structured.get("budget_bytes").is_none());
    assert_eq!(
        McpClient::structured_content(&compact_response).expect("structured")["mode"],
        "compact"
    );
}

#[test]
fn compact_get_keeps_complete_ids_and_valid_unicode_boundaries() {
    let (_dir, mut client) = setup_graph();
    let response = compact(&mut client, "node get concept:budget_00");
    assert!(!McpClient::tool_is_error(&response));
    assert!(result_bytes(&response) <= DEFAULT_BUDGET);
    let text = McpClient::tool_text(&response);
    assert!(text.contains("concept:budget_00"), "{text}");
    let data = step_data(&response, 0);
    assert_eq!(data["kind"], "get");
    assert_eq!(data["node"]["id"], "concept:budget_00");
    assert_eq!(data["node"]["name"], "Budget Konzept 预算 00");
    assert_eq!(data["node"]["description_truncated"], true);
    let description = data["node"]["description"].as_str().expect("description");
    assert!(description.contains('ü') || description.contains('预'));
    assert!(!description.contains('\u{fffd}'), "replacement character");

    let legacy_response = legacy(&mut client, "node get concept:budget_00");
    let legacy_node = &first_step(&legacy_response)["data"]["node"];
    assert_eq!(legacy_node["id"], "concept:budget_00");
    assert!(
        legacy_node["properties"]["description"]
            .as_str()
            .is_some_and(|value| value.len() > description.len())
    );
}

#[test]
fn compact_help_is_bounded_and_invalid_domains_are_actionable() {
    let (_dir, mut client) = setup_graph();

    let schema = client.call_tool("kg_help", json!({"domain": "schema"}));
    assert!(!McpClient::tool_is_error(&schema));
    assert!(result_bytes(&schema) <= REFERENCE_BUDGET);
    assert!(McpClient::tool_text(&schema).contains("kg_schema"));
    let structured = McpClient::structured_content(&schema).expect("structured");
    assert_eq!(structured["mode"], "compact");
    assert_eq!(structured["domain"], "schema");
    assert_eq!(
        structured["full_reference"]["response_mode"], "legacy",
        "{structured:#}"
    );

    let legacy_help = client.call_tool(
        "kg_help",
        json!({"domain": "schema", "response_mode": "legacy"}),
    );
    assert!(!McpClient::tool_is_error(&legacy_help));
    assert!(
        McpClient::tool_text(&legacy_help).len() > McpClient::tool_text(&schema).len(),
        "legacy help is not the full manual"
    );
    let legacy_structured = McpClient::structured_content(&legacy_help).expect("structured");
    assert_eq!(legacy_structured["domain"], "schema");
    assert!(legacy_structured.get("mode").is_none());

    let invalid = client.call_tool("kg_help", json!({"domain": "no-such-domain"}));
    assert!(McpClient::tool_is_error(&invalid));
    let structured = McpClient::structured_content(&invalid).expect("structured");
    assert_eq!(structured["error"]["code"], "invalid_argument");
    assert!(
        structured["error"]["recovery"]["available_domains"]
            .as_array()
            .is_some()
    );

    let tiny = client.call_tool("kg_help", json!({"domain": "all", "budget_bytes": 1024}));
    assert!(!McpClient::tool_is_error(&tiny));
    assert!(result_bytes(&tiny) <= 1024, "{} bytes", result_bytes(&tiny));
    assert!(
        McpClient::structured_content(&tiny)
            .expect("structured")
            .get("truncated")
            .is_none_or(|truncated| truncated == true)
    );
}

#[test]
fn compact_schema_summary_and_sections_are_bounded_and_complete() {
    let (_dir, mut client) = setup_graph();

    let summary = client.call_tool("kg_schema", json!({}));
    assert!(!McpClient::tool_is_error(&summary));
    assert!(result_bytes(&summary) <= REFERENCE_BUDGET);
    let structured = McpClient::structured_content(&summary).expect("structured");
    assert_eq!(structured["section"], "summary");
    assert_eq!(structured["mode"], "compact");
    let types = structured["valid_node_types"].as_array().expect("types");
    let relations = structured["valid_relations"].as_array().expect("relations");
    assert!(!types.is_empty() && !relations.is_empty());
    let text = McpClient::tool_text(&summary);
    for node_type in types {
        assert!(text.contains(node_type.as_str().expect("type")), "{text}");
    }
    for relation in relations {
        assert!(
            text.contains(relation.as_str().expect("relation")),
            "{text}"
        );
    }
    assert!(
        structured["type_to_prefix"]
            .as_object()
            .is_some_and(|mapping| !mapping.is_empty())
    );
    assert!(structured.get("edge_rules").is_none());

    for section in ["types", "relations", "edge_rules"] {
        let response = client.call_tool("kg_schema", json!({"section": section}));
        assert!(!McpClient::tool_is_error(&response), "{section}");
        assert!(
            result_bytes(&response) <= REFERENCE_BUDGET,
            "{section}: {} bytes",
            result_bytes(&response)
        );
        let structured = McpClient::structured_content(&response).expect("structured");
        assert_eq!(structured["section"], section);
        let returned = structured["returned"].as_u64().expect("returned");
        let total = structured["total"].as_u64().expect("total");
        let omitted = structured["omitted"].as_u64().expect("omitted");
        assert_eq!(returned + omitted, total);
        assert_eq!(structured["truncated"], omitted > 0);
        let entries = structured["entries"].as_array().expect("entries");
        assert_eq!(entries.len() as u64, returned);
        assert!(!entries.is_empty());
        for entry in entries {
            match section {
                "types" => {
                    assert!(entry["type"].is_string());
                    assert!(entry["prefix"].is_string() || entry["prefix"].is_null());
                }
                "relations" => {
                    assert!(entry["relation"].is_string());
                    assert!(entry["valid_source_types"].is_array());
                    assert!(entry["valid_target_types"].is_array());
                }
                _ => {
                    assert!(entry["relation"].is_string());
                    assert!(entry["valid_source_types"].is_array());
                    assert!(entry["valid_target_types"].is_array());
                }
            }
        }
    }

    let legacy_schema = client.call_tool(
        "kg_schema",
        json!({"response_mode": "legacy", "section": "summary"}),
    );
    assert!(legacy_schema.get("error").is_some(), "{legacy_schema:#}");
    let legacy_schema = client.call_tool("kg_schema", json!({"response_mode": "legacy"}));
    let structured = McpClient::structured_content(&legacy_schema).expect("structured");
    assert!(structured["edge_rules"].as_array().is_some());
    assert!(structured.get("mode").is_none());

    for args in [
        json!({"section": "nope"}),
        json!({"budget_bytes": 100}),
        json!({"response_mode": "nope"}),
        json!({"response_mode": "legacy", "budget_bytes": 1024}),
    ] {
        let response = client.call_tool("kg_schema", args.clone());
        assert!(
            response.get("error").is_some(),
            "expected protocol error for {args}: {response:#}"
        );
    }
}

#[test]
fn compact_script_invalid_params_fail_before_execution() {
    let (dir, mut client) = setup_graph();
    let script = "node add concept:never_created --type Concept --name Never --description x --domain-area testing --provenance U --confidence 0.9 --importance 0.5 --created-at \"2026-01-01T00:00:00Z\" --source test";
    for extra in [
        json!({"response_mode": "nope"}),
        json!({"budget_bytes": 100}),
        json!({"budget_bytes": 40000}),
        json!({"response_mode": "legacy", "budget_bytes": 4096}),
    ] {
        let response = compact_with(&mut client, script, extra.clone());
        assert!(
            response.get("error").is_some(),
            "expected protocol error for {extra}: {response:#}"
        );
    }
    drop(client);
    assert!(
        !node_ids(dir.path())
            .iter()
            .any(|id| id == "concept:never_created")
    );
}

#[test]
fn compact_rejects_more_than_64_steps_before_execution() {
    let (dir, mut client) = setup_graph();
    let script = (0..65)
        .map(|index| format!("find budget-{index:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    let response = compact(&mut client, &script);
    let error = response.get("error").expect("protocol error");
    assert!(
        error["data"]["error"].as_str().unwrap_or("").contains("64"),
        "{error:#}"
    );
    assert!(McpClient::structured_content(&response).is_none());

    let accepted = (0..64)
        .map(|_| "stats".to_owned())
        .collect::<Vec<_>>()
        .join("\n");
    let response = compact(&mut client, &accepted);
    assert!(response.get("error").is_none(), "{response:#}");
    drop(client);
    let ids = node_ids(dir.path());
    let fixture_nodes = ids.iter().filter(|id| !id.starts_with("^:")).count();
    assert_eq!(fixture_nodes, 31, "preflight must not execute: {ids:?}");
}

#[test]
fn compact_mixed_reads_and_writes_keep_authoritative_receipts() {
    let (dir, mut client) = setup_graph();
    let script = "find budget --limit 50\nnode add concept:budget_receipt --type Concept --name \"Receipt 预算\" --description \"Receipt node with mixed script 预算\" --domain-area testing --provenance U --confidence 0.9 --importance 0.8 --created-at \"2026-01-01T00:00:00Z\" --source test";
    let response = compact_with(&mut client, script, json!({"budget_bytes": 1024}));
    assert!(!McpClient::tool_is_error(&response));
    assert!(result_bytes(&response) <= DEFAULT_BUDGET);
    let structured = McpClient::structured_content(&response).expect("structured");
    assert_eq!(structured["total_steps"], 2);
    let read_omitted = structured["steps"][0].get("data").is_none()
        || structured["steps"][0]["data_omitted"] == "budget";
    assert!(
        read_omitted,
        "optional read should be omitted before the write receipt: {structured:#}"
    );
    let mutation = &structured["steps"][1];
    assert_eq!(mutation["data"]["kind"], "mutation");
    assert_eq!(mutation["data"]["operation"], "node_add");
    assert_eq!(mutation["data"]["commit"]["status"], "committed");
    assert_eq!(mutation["data"]["changed_ids"][0], "concept:budget_receipt");
    assert!(mutation.get("error").is_none());
    drop(client);
    let ids = node_ids(dir.path());
    assert!(ids.iter().any(|id| id == "concept:budget_receipt"));
    assert_eq!(
        ids.iter()
            .filter(|id| *id == "concept:budget_receipt")
            .count(),
        1
    );
}

#[test]
fn compact_mandatory_overflow_keeps_every_receipt_without_retry() {
    let (dir, mut client) = setup_graph();
    let script = (0..6)
        .map(|index| {
            format!(
                "node add concept:overflow_receipt_{index} --type Concept --name \"Overflow receipt {index} with a deliberately long name for byte accounting\" --description \"Overflow receipt {index} with enough detail to add bytes; this description is intentionally verbose so the mandatory receipts exceed a 1024 byte budget.\" --domain-area testing --provenance U --confidence 0.9 --importance 0.8 --created-at \"2026-01-01T00:00:00Z\" --source test --source docs/overflow.md"
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let response = compact_with(&mut client, &script, json!({"budget_bytes": 1024}));
    assert!(!McpClient::tool_is_error(&response));
    assert!(result_bytes(&response) > 1024);
    let structured = McpClient::structured_content(&response).expect("structured");
    assert_eq!(structured["budget_exceeded"], true);
    assert_eq!(structured["total_steps"], 6);
    for (index, step) in structured["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .enumerate()
    {
        assert_eq!(step["data"]["kind"], "mutation");
        assert_eq!(step["data"]["commit"]["status"], "committed");
        assert_eq!(
            step["data"]["changed_ids"][0],
            format!("concept:overflow_receipt_{index}")
        );
    }
    drop(client);
    let ids = node_ids(dir.path());
    for index in 0..6 {
        let expected = format!("concept:overflow_receipt_{index}");
        assert_eq!(
            ids.iter().filter(|id| id.as_str() == expected).count(),
            1,
            "write must not be retried"
        );
    }
}

#[test]
fn compact_export_receipt_is_mandatory_and_writes_the_file() {
    let (dir, mut client) = setup_graph();
    let path = dir.path().join("budget-export.json");
    let script = format!("kql \"node limit=100\"\nexport-json -o {}", path.display());
    let response = compact_with(&mut client, &script, json!({"budget_bytes": 1024}));
    assert!(!McpClient::tool_is_error(&response));
    let structured = McpClient::structured_content(&response).expect("structured");
    assert_eq!(structured["total_steps"], 2);
    let export = &structured["steps"][1];
    assert_eq!(export["data"]["kind"], "text");
    assert!(
        export["data"]["text"]
            .as_str()
            .is_some_and(|text| text.contains("budget-export.json")),
        "{export:#}"
    );
    assert!(export.get("data_omitted").is_none(), "{export:#}");
    drop(client);
    let exported = std::fs::read_to_string(&path).expect("export receipt file");
    assert!(
        exported.contains("concept:budget_00"),
        "export file content"
    );
}

#[test]
fn compact_read_overflow_is_actionable_and_never_claims_success() {
    let (_dir, mut client) = setup_graph();
    let response = compact_with(
        &mut client,
        "kql \"node limit=100\"",
        json!({"budget_bytes": 1024}),
    );
    assert!(McpClient::tool_is_error(&response));
    let structured = McpClient::structured_content(&response).expect("structured");
    assert_eq!(structured["error"]["code"], "response_budget_too_small");
    assert_eq!(structured["error"]["executed_steps"], 1);
    assert_eq!(structured["error"]["failed_steps"], 0);
    assert_eq!(
        structured["error"]["recovery"]["action"],
        "split_script_or_increase_budget"
    );
    assert!(structured.get("steps").is_none());
    let text = McpClient::tool_text(&response);
    assert!(text.contains("response_budget_too_small"), "{text}");
}

#[test]
fn compact_strict_and_best_effort_keep_their_execution_semantics() {
    let (_dir, mut client) = setup_graph();
    let script = "node get concept:missing\nfind budget";
    for (mode, expected) in [("strict", 1usize), ("best_effort", 2usize)] {
        let response = compact_with(&mut client, script, json!({"mode": mode}));
        assert!(McpClient::tool_is_error(&response), "{mode}");
        let structured = McpClient::structured_content(&response).expect("structured");
        assert_eq!(
            structured["total_steps"], expected,
            "{mode}: {structured:#}"
        );
        assert_eq!(structured["failed_steps"], 1);
        assert_eq!(structured["steps"][0]["error"]["code"], "not_found");
    }
}

#[test]
fn compact_uncertain_durability_stops_and_preserves_the_receipt() {
    let (dir, mut client) = setup_with_env(&[("KG_FAULT_INJECT", "dir_sync")]);
    let root = dir.path().join(".kg").join("graphs");
    std::fs::create_dir_all(&root).expect("create graph root");
    std::fs::write(root.join(format!("{GRAPH_NAME}.json")), GRAPH).expect("write fixture");
    create_graph(&mut client, "uncertain_graph");

    let script = (0..3)
        .map(|index| {
            format!(
                "kg uncertain_graph node add concept:uncertain_{index} --type Concept --name \"Uncertain {index}\" --description test --domain-area testing --provenance U --confidence 0.9 --importance 0.8 --created-at \"2026-01-01T00:00:00Z\" --source test"
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let response = client.call_tool("kg", json!({ "script": script }));
    assert!(McpClient::tool_is_error(&response));
    let structured = McpClient::structured_content(&response).expect("structured");
    assert_eq!(structured["total_steps"], 1);
    let step = &structured["steps"][0];
    assert_eq!(step["commit"]["status"], "durability_uncertain");
    assert_eq!(step["error"]["code"], "durability_uncertain");
    assert!(
        step["commit"]["warnings"]
            .as_array()
            .is_some_and(|warnings| !warnings.is_empty())
    );
    drop(client);
    let ids = node_ids_for(dir.path(), "uncertain_graph");
    assert!(ids.iter().any(|id| id == "concept:uncertain_0"));
    assert!(!ids.iter().any(|id| id == "concept:uncertain_1"));
}
