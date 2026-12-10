//! Typed MCP node creation (`kg_node_add`, sprint-014-story-typed-node-add).
//!
//! Real stdio tests: literal values survive without script quoting, graph
//! routing honors explicit scope and the immutable instance default, invalid
//! or duplicate input reports a coded `not_committed` error without touching
//! graph bytes, and persisted data matches canonical CLI create.

mod common;

use common::mcp::{McpClient, graph_path, run_kg_cli, setup, setup_with_env};
use serde_json::{Value, json};

fn structured(response: &Value) -> Value {
    McpClient::structured_content(response)
        .cloned()
        .expect("structuredContent")
}

fn valid_args(graph: &str, id: &str) -> Value {
    json!({
        "graph": graph,
        "id": id,
        "type": "Concept",
        "name": "Smart Fridge",
        "description": "A fridge that reports itself; semicolons are literal",
        "domain_area": "kitchen",
        "provenance": "U",
        "sources": ["DOC docs/fridge.md"],
        "confidence": 0.9,
        "importance": 0.8,
        "created_at": "2026-01-01T00:00:00Z",
        "facts": ["keeps food cold"],
        "aliases": ["smart fridge"]
    })
}

fn graph_bytes(cwd: &std::path::Path, graph: &str) -> Vec<u8> {
    std::fs::read(graph_path(cwd, graph)).expect("graph bytes")
}

fn load_nodes(cwd: &std::path::Path, graph: &str) -> Vec<kg::Node> {
    common::load_graph(&graph_path(cwd, graph)).nodes
}

fn nodes_with_id(cwd: &std::path::Path, graph: &str, id: &str) -> Vec<kg::Node> {
    load_nodes(cwd, graph)
        .into_iter()
        .filter(|node| node.id == id)
        .collect()
}

fn assert_ok_receipt(response: &Value, graph: &str, id: &str) {
    assert!(
        !McpClient::tool_is_error(response),
        "expected success: {response:#}"
    );
    let receipt = structured(response);
    assert_eq!(receipt["status"], "ok", "{receipt:#}");
    assert_eq!(receipt["graph"], graph, "{receipt:#}");
    assert_eq!(receipt["id"], id, "{receipt:#}");
    assert_eq!(receipt["operation"], "node.add", "{receipt:#}");
    assert_eq!(receipt["commit"]["status"], "committed", "{receipt:#}");
}

fn assert_error_receipt(
    response: &Value,
    code: &str,
    reason: &str,
    recovery_action: &str,
    commit_status: &str,
) {
    assert!(
        McpClient::tool_is_error(response),
        "expected typed error result: {response:#}"
    );
    assert!(
        response.get("error").is_none(),
        "semantic failures must not be protocol errors: {response:#}"
    );
    let receipt = structured(response);
    assert_eq!(receipt["status"], "error", "{receipt:#}");
    assert_eq!(receipt["error"]["code"], code, "{receipt:#}");
    assert_eq!(receipt["error"]["reason"], reason, "{receipt:#}");
    assert_eq!(
        receipt["error"]["recovery"]["action"], recovery_action,
        "{receipt:#}"
    );
    assert_eq!(receipt["commit"]["status"], commit_status, "{receipt:#}");
}

#[test]
fn tool_inventory_registers_kg_node_add() {
    let (_dir, mut client) = setup();
    let tools = client.list_tools();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    let mut names = names;
    names.sort();
    assert_eq!(
        names,
        vec![
            "kg",
            "kg_find",
            "kg_get",
            "kg_help",
            "kg_node_add",
            "kg_schema"
        ]
    );
}

#[test]
fn valid_create_round_trips_literal_unicode_and_script_like_values() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "project"]);

    let mut args = valid_args("project", "concept:smart_fridge");
    args["name"] = json!("Zażółć \"Smart\" Fridge");
    args["description"] = json!("multi; word \"quoted\" --name not-a-flag\nsecond line");
    args["facts"] = json!([
        "quote \" and semicolon; inside",
        "zażółć gęślą jaźń",
        "'; DROP TABLE nodes; --"
    ]);
    args["aliases"] = json!(["smart fridge; the \"loud\" one"]);
    args["sources"] = json!(["DOC docs/fridge; notes.md", "CONVERSATION 2026-01-02 chat"]);

    let response = client.call_tool("kg_node_add", args);
    assert_ok_receipt(&response, "project", "concept:smart_fridge");
    assert!(
        McpClient::tool_text(&response).contains("concept:smart_fridge"),
        "text receipt must carry the normalized id: {}",
        McpClient::tool_text(&response)
    );

    let nodes = nodes_with_id(cwd, "project", "concept:smart_fridge");
    assert_eq!(nodes.len(), 1);
    let node = &nodes[0];
    assert_eq!(node.name, "Zażółć \"Smart\" Fridge");
    assert_eq!(
        node.properties.description,
        "multi; word \"quoted\" --name not-a-flag\nsecond line"
    );
    let mut stored_facts = node.properties.key_facts.clone();
    stored_facts.sort();
    let mut expected_facts = vec![
        "quote \" and semicolon; inside",
        "zażółć gęślą jaźń",
        "'; DROP TABLE nodes; --",
    ];
    expected_facts.sort();
    assert_eq!(stored_facts, expected_facts);
    assert_eq!(
        node.properties.alias,
        vec!["smart fridge; the \"loud\" one"]
    );
    let mut stored_sources = node.source_files.clone();
    stored_sources.sort();
    assert_eq!(
        stored_sources,
        vec!["CONVERSATION 2026-01-02 chat", "DOC docs/fridge; notes.md"]
    );

    // An independent MCP session retrieves the node from the intended graph.
    let mut other = McpClient::spawn(cwd);
    let response = other.call_tool(
        "kg",
        json!({ "graph": "project", "script": "get concept:smart_fridge" }),
    );
    assert!(!McpClient::tool_is_error(&response), "{response:#}");
    let text = McpClient::tool_text(&response);
    assert!(text.contains("zażółć"), "fact round trip: {text}");
}

#[test]
fn missing_and_invalid_fields_are_coded_errors_without_mutation() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "project"]);
    let before = graph_bytes(cwd, "project");

    let without = |key: &str| {
        let mut args = valid_args("project", "concept:new_node");
        args.as_object_mut().expect("args").remove(key);
        args
    };
    let with = |key: &str, value: Value| {
        let mut args = valid_args("project", "concept:new_node");
        args[key] = value;
        args
    };

    let cases: Vec<(Value, &str, &str)> = vec![
        (without("id"), "missing_field", "id"),
        (without("type"), "missing_field", "type"),
        (without("name"), "missing_field", "name"),
        (with("name", json!("   ")), "missing_field", "name"),
        (without("description"), "missing_field", "description"),
        (without("domain_area"), "missing_field", "domain_area"),
        (without("provenance"), "missing_field", "provenance"),
        (
            with("provenance", json!("X")),
            "invalid_value",
            "provenance",
        ),
        (without("sources"), "missing_field", "sources"),
        (with("sources", json!([])), "invalid_value", "sources"),
        (with("sources", json!(["  "])), "invalid_value", "source"),
        (
            with("sources", json!(["CONVERSATION not-a-date chat"])),
            "invalid_value",
            "source",
        ),
        (
            with("confidence", json!(1.5)),
            "invalid_value",
            "confidence",
        ),
        (
            with("confidence", json!(-0.1)),
            "invalid_value",
            "confidence",
        ),
        (
            with("importance", json!(2.0)),
            "invalid_value",
            "importance",
        ),
        (
            with("created_at", json!("2026-13-01T00:00:00Z")),
            "invalid_value",
            "created_at",
        ),
        (
            with("created_at", json!("yesterday")),
            "invalid_value",
            "created_at",
        ),
        (
            with("valid_from", json!("2026-13-01")),
            "invalid_value",
            "valid_from",
        ),
        (with("id", json!("bug:smart_fridge")), "invalid_value", "id"),
        (
            with("id", json!("concept:Has Spaces")),
            "invalid_value",
            "id",
        ),
        (
            with("bogus_field", json!(1)),
            "invalid_syntax",
            "bogus_field",
        ),
    ];

    for (args, reason, needle) in cases {
        let response = client.call_tool("kg_node_add", args);
        let code = if reason == "invalid_syntax" {
            "invalid_argument"
        } else {
            "validation"
        };
        assert_error_receipt(
            &response,
            code,
            reason,
            "correct_arguments",
            "not_committed",
        );
        let message = structured(&response)["error"]["message"]
            .as_str()
            .expect("error message")
            .to_owned();
        assert!(
            message.contains(needle),
            "error for {needle} must name the field: {message}"
        );
        assert_eq!(
            graph_bytes(cwd, "project"),
            before,
            "invalid input ({needle}) must not mutate graph bytes"
        );
    }
    assert!(nodes_with_id(cwd, "project", "concept:new_node").is_empty());
}

#[test]
fn duplicate_id_is_a_conflict_without_upsert_or_mutation() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "project"]);

    let response = client.call_tool("kg_node_add", valid_args("project", "concept:fridge"));
    assert_ok_receipt(&response, "project", "concept:fridge");
    let before = graph_bytes(cwd, "project");

    let mut again = valid_args("project", "concept:fridge");
    again["name"] = json!("Replacement");
    let response = client.call_tool("kg_node_add", again);
    assert_error_receipt(
        &response,
        "conflict",
        "duplicate_id",
        "check_existing_node",
        "not_committed",
    );
    assert!(
        structured(&response)["error"]["recovery"]["example"].is_null(),
        "conflict recovery must not suggest repeating the write"
    );
    assert_eq!(graph_bytes(cwd, "project"), before);

    let nodes = nodes_with_id(cwd, "project", "concept:fridge");
    assert_eq!(nodes.len(), 1, "duplicate must not upsert a second node");
    assert_eq!(nodes[0].name, "Smart Fridge", "existing node untouched");
}

#[test]
fn explicit_graph_wins_and_graphless_uses_immutable_default() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let cwd = dir.path();
    common::write_config(cwd, "default_graph = \"project\"\n");
    run_kg_cli(cwd, &["create", "project"]);
    run_kg_cli(cwd, &["create", "host"]);
    let mut client = McpClient::spawn(cwd);

    // Graphless create lands in the configured default (project).
    let mut args = valid_args("project", "concept:defaulted");
    args.as_object_mut().expect("args").remove("graph");
    let response = client.call_tool("kg_node_add", args);
    assert_ok_receipt(&response, "project", "concept:defaulted");

    // Explicit host wins and must not touch project bytes.
    let project_before = graph_bytes(cwd, "project");
    let response = client.call_tool("kg_node_add", valid_args("host", "concept:host_only"));
    assert_ok_receipt(&response, "host", "concept:host_only");
    assert_eq!(
        graph_bytes(cwd, "project"),
        project_before,
        "explicit host create must not write project"
    );

    // The next graphless request still uses project: explicit scope never leaks.
    let mut args = valid_args("project", "concept:defaulted_again");
    args.as_object_mut().expect("args").remove("graph");
    let response = client.call_tool("kg_node_add", args);
    assert_ok_receipt(&response, "project", "concept:defaulted_again");

    assert!(
        load_nodes(cwd, "host")
            .iter()
            .all(|node| node.id != "concept:defaulted")
    );
    assert!(
        load_nodes(cwd, "project")
            .iter()
            .all(|node| node.id != "concept:host_only")
    );

    // A missing explicit graph reports bounded hints and writes nowhere.
    let project_before = graph_bytes(cwd, "project");
    let host_before = graph_bytes(cwd, "host");
    let response = client.call_tool(
        "kg_node_add",
        valid_args("missing_graph_xyz", "concept:nowhere"),
    );
    assert_error_receipt(
        &response,
        "not_found",
        "graph_not_found",
        "select_graph",
        "not_committed",
    );
    let hints = structured(&response)["error"]["recovery"]["graphs"]
        .as_array()
        .expect("graph hints")
        .clone();
    assert!(
        hints.iter().any(|name| name == "project") && hints.iter().any(|name| name == "host"),
        "hints must list existing graphs without choosing one: {hints:?}"
    );
    assert_eq!(graph_bytes(cwd, "project"), project_before);
    assert_eq!(graph_bytes(cwd, "host"), host_before);
}

#[test]
fn graphless_create_without_default_is_graph_required() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "only_graph"]);
    let before = graph_bytes(cwd, "only_graph");

    let mut args = valid_args("only_graph", "concept:orphan");
    args.as_object_mut().expect("args").remove("graph");
    let response = client.call_tool("kg_node_add", args);
    assert_error_receipt(
        &response,
        "graph_required",
        "graph_required",
        "select_graph",
        "not_committed",
    );
    let hints = structured(&response)["error"]["recovery"]["graphs"]
        .as_array()
        .expect("graph hints")
        .clone();
    assert!(
        hints.iter().any(|name| name == "only_graph"),
        "graph_required hints must list existing graphs: {hints:?}"
    );
    assert_eq!(graph_bytes(cwd, "only_graph"), before);
    assert!(nodes_with_id(cwd, "only_graph", "concept:orphan").is_empty());
}

#[test]
fn persisted_node_matches_canonical_cli_create_with_fixed_dates() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "via_mcp"]);
    run_kg_cli(cwd, &["create", "via_cli"]);

    // Type-code id: receipt and storage must carry the normalized ID.
    let args = valid_args("via_mcp", "K:typed_parity");
    let response = client.call_tool("kg_node_add", args);
    assert_ok_receipt(&response, "via_mcp", "concept:typed_parity");

    run_kg_cli(
        cwd,
        &[
            "graph",
            "via_cli",
            "node",
            "add",
            "K:typed_parity",
            "--type",
            "Concept",
            "--name",
            "Smart Fridge",
            "--description",
            "A fridge that reports itself; semicolons are literal",
            "--domain-area",
            "kitchen",
            "--provenance",
            "U",
            "--confidence",
            "0.9",
            "--importance",
            "0.8",
            "--created-at",
            "2026-01-01T00:00:00Z",
            "--fact",
            "keeps food cold",
            "--alias",
            "smart fridge",
            "--source",
            "DOC docs/fridge.md",
        ],
    );

    let mcp_nodes = nodes_with_id(cwd, "via_mcp", "concept:typed_parity");
    let cli_nodes = nodes_with_id(cwd, "via_cli", "concept:typed_parity");
    assert_eq!(mcp_nodes.len(), 1);
    assert_eq!(cli_nodes.len(), 1);
    assert_eq!(
        serde_json::to_value(&mcp_nodes[0]).expect("serialize mcp node"),
        serde_json::to_value(&cli_nodes[0]).expect("serialize cli node"),
        "typed MCP create must persist exactly the canonical CLI node"
    );
}

#[test]
fn precommit_fault_reports_not_committed_and_preserves_graph() {
    let (dir, mut client) = setup_with_env(&[("KG_FAULT_INJECT", "pre_commit")]);
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "faulty"]);
    let before = graph_bytes(cwd, "faulty");

    let response = client.call_tool("kg_node_add", valid_args("faulty", "concept:never"));
    assert!(McpClient::tool_is_error(&response), "{response:#}");
    let receipt = structured(&response);
    assert_eq!(receipt["status"], "error", "{receipt:#}");
    assert_eq!(receipt["error"]["code"], "io", "{receipt:#}");
    assert_eq!(
        receipt["error"]["recovery"]["action"], "continue_without_kg",
        "{receipt:#}"
    );
    assert_eq!(receipt["commit"]["status"], "not_committed", "{receipt:#}");
    assert_eq!(graph_bytes(cwd, "faulty"), before);
    assert!(nodes_with_id(cwd, "faulty", "concept:never").is_empty());
}

#[test]
fn uncertain_durability_is_not_success_and_is_never_retried() {
    let (dir, mut client) = setup_with_env(&[("KG_FAULT_INJECT", "dir_sync")]);
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "uncertain"]);

    let response = client.call_tool("kg_node_add", valid_args("uncertain", "concept:maybe"));
    assert_error_receipt(
        &response,
        "durability_uncertain",
        "durability_uncertain",
        "inspect_commit",
        "durability_uncertain",
    );
    let receipt = structured(&response);
    assert!(
        !receipt["commit"]["warnings"]
            .as_array()
            .expect("commit warnings")
            .is_empty(),
        "uncertain receipt must carry the coded warning: {receipt:#}"
    );
    // The primary write executed exactly once; it is preserved, not retried.
    let nodes = load_nodes(cwd, "uncertain");
    assert_eq!(
        nodes
            .iter()
            .filter(|node| node.id == "concept:maybe")
            .count(),
        1
    );
}

#[test]
fn committed_write_propagates_derived_data_warnings() {
    let (dir, mut client) =
        setup_with_env(&[("KG_FAULT_INJECT", "event_log"), ("KG_EVENT_LOG", "1")]);
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "warned"]);

    let response = client.call_tool("kg_node_add", valid_args("warned", "concept:warned_node"));
    assert_ok_receipt(&response, "warned", "concept:warned_node");
    let receipt = structured(&response);
    let mut codes: Vec<&str> = receipt["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .map(|warning| warning["code"].as_str().expect("warning code"))
        .collect();
    codes.extend(
        receipt["commit"]["warnings"]
            .as_array()
            .map(|warnings| warnings.iter())
            .into_iter()
            .flatten()
            .map(|warning| warning["code"].as_str().expect("warning code")),
    );
    assert!(
        codes.contains(&"event_log_failed"),
        "committed receipt must carry the event-log warning code: {receipt:#}"
    );
    assert_eq!(nodes_with_id(cwd, "warned", "concept:warned_node").len(), 1);
}

#[test]
fn concurrent_same_id_adds_commit_exactly_once() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let cwd = dir.path().to_path_buf();
    run_kg_cli(&cwd, &["create", "race"]);
    let mut first = McpClient::spawn(&cwd);
    let mut second = McpClient::spawn(&cwd);

    let results: Vec<Value> = std::thread::scope(|scope| {
        let a =
            scope.spawn(|| first.call_tool("kg_node_add", valid_args("race", "concept:contested")));
        let b = scope
            .spawn(|| second.call_tool("kg_node_add", valid_args("race", "concept:contested")));
        vec![
            a.join().expect("first call"),
            b.join().expect("second call"),
        ]
    });

    let successes = results
        .iter()
        .filter(|response| !McpClient::tool_is_error(response))
        .count();
    let conflicts = results
        .iter()
        .filter(|response| structured(response)["error"]["reason"] == "duplicate_id")
        .count();
    assert_eq!(successes, 1, "exactly one add may commit: {results:#?}");
    assert_eq!(conflicts, 1, "the losing add must be a duplicate conflict");
    assert_eq!(
        load_nodes(&cwd, "race")
            .iter()
            .filter(|node| node.id == "concept:contested")
            .count(),
        1
    );
}
