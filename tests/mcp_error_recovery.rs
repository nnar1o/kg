//! Actionable MCP error recovery (sprint-014-story-actionable-mcp-errors).
//!
//! Recognized SCL syntax errors must never fall through to canonical CLI
//! parsing, semantic failures carry a typed `reason`/`recovery`, legitimate
//! no-match searches stay successful, and invalid inputs never mutate.

mod common;

use common::mcp::{McpClient, create_graph, graph_path, run_kg, run_kg_text_with_graph, setup};
use serde_json::{Value, json};

fn first_step(response: &Value) -> Value {
    McpClient::structured_content(response).expect("structuredContent")["steps"][0].clone()
}

fn step_error(response: &Value) -> Value {
    first_step(response)["error"].clone()
}

fn setup_with_node(graph: &str) -> (tempfile::TempDir, McpClient) {
    let (dir, mut client) = setup();
    create_graph(&mut client, graph);
    let text = run_kg_text_with_graph(
        &mut client,
        graph,
        "add concept:fridge --name \"Smart Fridge\"",
    );
    assert!(text.contains("add"), "fixture add failed: {text}");
    (dir, client)
}

#[test]
fn recognized_invalid_flag_is_scl_error_without_canonical_fallthrough_or_mutation() {
    let (dir, mut client) = setup_with_node("err_graph");
    let before = std::fs::read(graph_path(dir.path(), "err_graph")).expect("graph bytes");

    for script in ["find fridge --bogus", "add concept:new_node --bogus x"] {
        let response = client.call_tool(
            "kg",
            json!({ "graph": "err_graph", "script": script, "response_mode": "legacy" }),
        );
        assert!(McpClient::tool_is_error(&response), "script: {script}");
        let error = step_error(&response);
        assert_eq!(
            error["code"], "invalid_argument",
            "script: {script}: {error}"
        );
        assert_eq!(
            error["reason"], "invalid_syntax",
            "script: {script}: {error}"
        );
        assert_eq!(
            error["recovery"]["action"], "correct_arguments",
            "script: {script}: {error}"
        );
        let text = McpClient::tool_text(&response);
        assert!(text.contains("--bogus"), "script: {script}: {text}");
        assert!(
            !text.contains("unrecognized subcommand"),
            "recognized SCL error fell through to canonical parsing: {text}"
        );
    }

    let after = std::fs::read(graph_path(dir.path(), "err_graph")).expect("graph bytes");
    assert_eq!(before, after, "invalid inputs must not mutate the graph");
}

#[test]
fn missing_fields_report_missing_field_reason_without_mutation() {
    let (dir, mut client) = setup_with_node("field_graph");
    let before = std::fs::read(graph_path(dir.path(), "field_graph")).expect("graph bytes");

    let cases: [(&str, &str); 3] = [
        ("find", "query"),
        ("add concept:other_node --name", "--name"),
        (
            "strict; add concept:strict_node --name Strict",
            "--provenance",
        ),
    ];
    for (script, needle) in cases {
        let response = client.call_tool(
            "kg",
            json!({ "graph": "field_graph", "script": script, "response_mode": "legacy" }),
        );
        assert!(McpClient::tool_is_error(&response), "script: {script}");
        // The `strict` directive itself is a successful step; find the error step.
        let steps = McpClient::structured_content(&response).expect("structured")["steps"]
            .as_array()
            .expect("steps")
            .clone();
        let error = steps
            .iter()
            .find(|step| !step["error"].is_null())
            .expect("error step")["error"]
            .clone();
        assert_eq!(
            error["reason"], "missing_field",
            "script: {script}: {error}"
        );
        assert_eq!(
            error["recovery"]["action"], "correct_arguments",
            "script: {script}: {error}"
        );
        assert!(
            error["message"].as_str().expect("message").contains(needle),
            "script: {script}: {error}"
        );
    }

    let after = std::fs::read(graph_path(dir.path(), "field_graph")).expect("graph bytes");
    assert_eq!(
        before, after,
        "missing-field inputs must not mutate the graph"
    );
}

#[test]
fn malformed_quotes_report_invalid_syntax_without_fallthrough() {
    let (_dir, mut client) = setup_with_node("quote_graph");

    let response = client.call_tool(
        "kg",
        json!({ "graph": "quote_graph", "script": "find \"unterminated" }),
    );
    assert!(McpClient::tool_is_error(&response));
    let error = step_error(&response);
    assert_eq!(error["code"], "invalid_argument", "{error}");
    assert_eq!(error["reason"], "invalid_syntax", "{error}");
    let text = McpClient::tool_text(&response);
    assert!(
        !text.contains("unrecognized subcommand"),
        "tokenizer error fell through to canonical parsing: {text}"
    );
}

#[test]
fn unquoted_multiword_find_is_valid_and_sql_like_text_is_literal() {
    let (_dir, mut client) = setup_with_node("word_graph");

    let response = client.call_tool(
        "kg",
        json!({ "graph": "word_graph", "script": "find smart fridge" }),
    );
    assert!(
        !McpClient::tool_is_error(&response),
        "unquoted multiword find failed: {}",
        McpClient::tool_text(&response)
    );
    let text = McpClient::tool_text(&response);
    assert!(text.contains("concept:fridge"), "{text}");

    // SQL-looking text is a literal query, never a command: no-match success.
    let response = client.call_tool(
        "kg",
        json!({ "graph": "word_graph", "script": "find nodes where the fridge is broken" }),
    );
    assert!(
        !McpClient::tool_is_error(&response),
        "literal no-match must stay successful: {}",
        McpClient::tool_text(&response)
    );
    assert!(first_step(&response)["error"].is_null());
}

#[test]
fn absent_graph_and_absent_node_have_distinct_typed_reasons() {
    let (_dir, mut client) = setup_with_node("hints_graph");

    // Missing graph via the top-level graph argument: bounded hints, no guess.
    let response = client.call_tool(
        "kg",
        json!({ "graph": "missing_graph_xyz", "script": "find fridge" }),
    );
    assert!(McpClient::tool_is_error(&response));
    let error = step_error(&response);
    assert_eq!(error["code"], "not_found", "{error}");
    assert_eq!(error["reason"], "graph_not_found", "{error}");
    assert_eq!(error["recovery"]["action"], "select_graph", "{error}");
    let hints = error["recovery"]["graphs"]
        .as_array()
        .expect("bounded graph hints");
    assert!(
        hints.iter().any(|name| name == "hints_graph"),
        "hints must list existing graphs without choosing one: {error}"
    );
    assert!(
        error["recovery"]["example"].is_null(),
        "missing-graph recovery must not guess an executable example: {error}"
    );

    // Missing graph via explicit canonical syntax keeps the same reason.
    let response = run_kg(&mut client, "kg missing_graph_xyz node find fridge");
    let error = step_error(&response);
    assert_eq!(error["code"], "not_found", "{error}");
    assert_eq!(error["reason"], "graph_not_found", "{error}");

    // Missing node in an existing graph is a different typed reason.
    let response = client.call_tool(
        "kg",
        json!({ "graph": "hints_graph", "script": "get concept:missing_node" }),
    );
    assert!(McpClient::tool_is_error(&response));
    let error = step_error(&response);
    assert_eq!(error["code"], "not_found", "{error}");
    assert_eq!(error["reason"], "node_not_found", "{error}");
    assert_eq!(
        error["recovery"]["action"], "check_existing_node",
        "{error}"
    );
}

#[test]
fn valid_canonical_fallback_and_no_match_success_are_preserved() {
    let (_dir, mut client) = setup_with_node("opencode");

    let response = run_kg(&mut client, "kg opencode node find fridge");
    assert!(
        !McpClient::tool_is_error(&response),
        "valid canonical fallback regressed: {}",
        McpClient::tool_text(&response)
    );
    assert!(McpClient::tool_text(&response).contains("concept:fridge"));

    let response = client.call_tool(
        "kg",
        json!({ "graph": "opencode", "script": "find zzz_no_match_anywhere" }),
    );
    assert!(
        !McpClient::tool_is_error(&response),
        "no-match must succeed"
    );
    assert_eq!(first_step(&response)["ok"], true);
    assert!(first_step(&response)["error"].is_null());
}

#[test]
fn unsupported_graph_forms_are_actionable_and_kg_command_is_not_registered() {
    let (_dir, mut client) = setup_with_node("form_graph");

    let tools = client.list_tools();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        vec![
            "kg",
            "kg_find",
            "kg_get",
            "kg_help",
            "kg_node_add",
            "kg_schema"
        ]
    );
    assert!(!names.contains(&"kg_command"), "kg_command must not return");

    // An actual help request inside a script is a successful step, and the
    // kg_help migration target answers for a domain.
    let response = run_kg(&mut client, "help find");
    assert!(
        !McpClient::tool_is_error(&response),
        "help request failed: {}",
        McpClient::tool_text(&response)
    );
    let response = client.call_tool("kg_help", json!({ "domain": "node" }));
    assert!(!McpClient::tool_is_error(&response));

    // Unknown tool names are protocol errors, not semantic tool results.
    let response = client.call_tool("kg_command", json!({ "args": ["stats"] }));
    assert!(
        response.get("error").is_some(),
        "unknown tool must be a JSON-RPC error: {response}"
    );

    for (script, needle) in [("graph use host", "use host"), ("graph stats", "stats")] {
        let response = run_kg(&mut client, script);
        assert!(McpClient::tool_is_error(&response), "script: {script}");
        let error = step_error(&response);
        assert_eq!(
            error["code"], "invalid_argument",
            "script: {script}: {error}"
        );
        assert_eq!(
            error["reason"], "unsupported_command",
            "script: {script}: {error}"
        );
        assert_eq!(
            error["recovery"]["action"], "correct_arguments",
            "script: {script}: {error}"
        );
        let example = error["recovery"]["example"]["arguments"]["script"]
            .as_str()
            .expect("recovery example script");
        assert!(example.contains(needle), "script: {script}: {error}");
    }
}

#[test]
fn invalid_params_are_protocol_errors_semantic_errors_are_tool_results() {
    let (_dir, mut client) = setup_with_node("param_graph");

    // Transport/parameter validation stays a JSON-RPC invalid-params error.
    let response = client.call_tool(
        "kg",
        json!({ "graph": "param_graph", "script": "stats", "mode": "fast" }),
    );
    assert!(
        response.get("error").is_some(),
        "invalid mode must be a protocol error: {response}"
    );

    // Semantic failures are typed tool results with isError, not opaque RPC errors.
    let response = client.call_tool(
        "kg",
        json!({ "graph": "param_graph", "script": "get concept:missing_node" }),
    );
    assert!(response.get("error").is_none(), "{response}");
    assert!(McpClient::tool_is_error(&response));

    // One-step recovery: a corrected call succeeds on the same client.
    let bad = client.call_tool(
        "kg",
        json!({ "graph": "param_graph", "script": "find fridge --bogus" }),
    );
    assert!(McpClient::tool_is_error(&bad));
    let good = client.call_tool(
        "kg",
        json!({ "graph": "param_graph", "script": "find fridge" }),
    );
    assert!(
        !McpClient::tool_is_error(&good),
        "corrected one-step recovery failed: {}",
        McpClient::tool_text(&good)
    );
}

#[test]
fn strict_stops_on_scl_error_best_effort_continues() {
    let (_dir, mut client) = setup_with_node("mode_graph");
    let script = "find fridge --bogus; stats";

    let response = client.call_tool(
        "kg",
        json!({ "graph": "mode_graph", "script": script, "mode": "best_effort" }),
    );
    let steps = McpClient::structured_content(&response).expect("structured")["steps"]
        .as_array()
        .expect("steps");
    assert_eq!(steps.len(), 2, "best_effort must continue: {response}");
    assert_eq!(steps[1]["ok"], true);

    let response = client.call_tool(
        "kg",
        json!({ "graph": "mode_graph", "script": script, "mode": "strict" }),
    );
    let steps = McpClient::structured_content(&response).expect("structured")["steps"]
        .as_array()
        .expect("steps");
    assert_eq!(
        steps.len(),
        1,
        "strict must stop at first error: {response}"
    );
}

#[test]
fn duplicate_write_conflict_advises_inspection_not_blind_retry() {
    let (_dir, mut client) = setup_with_node("dupe_graph");

    let response = client.call_tool(
        "kg",
        json!({ "graph": "dupe_graph", "script": "add concept:fridge --name Again" }),
    );
    assert!(McpClient::tool_is_error(&response));
    let error = step_error(&response);
    assert_eq!(error["code"], "conflict", "{error}");
    assert_eq!(error["reason"], "duplicate_id", "{error}");
    assert_eq!(
        error["recovery"]["action"], "check_existing_node",
        "{error}"
    );
    assert!(
        error["recovery"]["example"].is_null(),
        "conflict recovery must not suggest repeating the mutation: {error}"
    );
}
