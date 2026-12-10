mod common;

use std::path::Path;

use common::mcp::{McpClient, run_kg, run_kg_cli, run_kg_text, run_kg_with_graph, setup};
use serde_json::{Value, json};
use tempfile::TempDir;

/// Add a Concept node through the CLI so the review parity test can build a
/// temporal graph without a live MCP client.
fn add_review_node(cwd: &Path, graph: &str, id: &str, name: &str, valid_to: &str) {
    let mut args = vec![
        "graph",
        graph,
        "node",
        "add",
        id,
        "--type",
        "Concept",
        "--name",
        name,
        "--description",
        "review parity node",
        "--domain-area",
        "review",
        "--provenance",
        "U",
        "--confidence",
        "0.9",
        "--created-at",
        "2026-01-01T00:00:00Z",
        "--source",
        "DOC docs/review.md",
        "--fact",
        "review fact",
    ];
    if !valid_to.is_empty() {
        args.push("--valid-to");
        args.push(valid_to);
    }
    run_kg_cli(cwd, &args);
}

// ---------------------------------------------------------------------------

#[test]
fn mcp_lists_exactly_typed_read_tools() {
    let (_dir, mut client) = setup();

    let response = client.list_tools();
    let tools = response["result"]["tools"]
        .as_array()
        .expect("result.tools array");

    // Sprint 014 typed reads add kg_find and kg_get; the sprint-final
    // inventory also gains kg_node_add when that story integrates.
    assert_eq!(tools.len(), 5, "expected exactly 5 MCP tools");

    let mut names: Vec<&str> = tools
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
        .collect();
    names.sort();

    assert_eq!(
        names,
        vec!["kg", "kg_find", "kg_get", "kg_help", "kg_schema"]
    );

    let kg_tool = tools
        .iter()
        .find(|tool| tool["name"] == "kg")
        .expect("kg tool");
    assert!(kg_tool["inputSchema"]["properties"]["graph"].is_object());
    let graph_description = kg_tool["inputSchema"]["properties"]["graph"]["description"]
        .as_str()
        .expect("graph description");
    assert!(graph_description.contains("active graph"));
}

#[test]
fn mcp_kg_rejects_graph_scoped_scl_without_graph() {
    let (_dir, mut client) = setup();

    let response = run_kg(&mut client, "find refrigerator");

    assert!(McpClient::tool_is_error(&response));
    let text = McpClient::tool_text(&response);
    assert!(text.contains("top-level `graph` argument"), "{}", text);
    assert!(text.contains("use <graph>"), "{}", text);
    assert!(text.contains("kg <graph>"), "{}", text);
}

#[test]
fn mcp_kg_rejects_graphless_canonical_commands() {
    let (_dir, mut client) = setup();

    for script in ["kg --event-log vectors stats", "--legacy node find query"] {
        let response = run_kg(&mut client, script);
        assert!(McpClient::tool_is_error(&response), "script: {script}");
        let text = McpClient::tool_text(&response);
        assert!(text.contains("top-level `graph` argument"), "{}", text);
        assert!(text.contains("use <graph>"), "{}", text);
        assert!(text.contains("kg <graph>"), "{}", text);
    }
}

#[test]
fn mcp_removed_feedback_commands_fail() {
    let (_dir, mut client) = setup();

    for script in [
        "kg --event-log feedback-summary",
        "kg fridge feedback-summary",
        "feedback abc123 yes",
        "kg fridge node find query --skip-feedback",
        "kg fridge node find query --with-feedback",
    ] {
        let response = run_kg(&mut client, script);
        assert!(McpClient::tool_is_error(&response), "script: {script}");
    }
}

#[test]
fn mcp_kg_preserves_global_graph_admin_commands_without_graph() {
    let (_dir, mut client) = setup();

    for script in ["list", "kg list", "kg --event-log list"] {
        let response = run_kg(&mut client, script);
        assert!(!McpClient::tool_is_error(&response), "script: {script}");
    }
}

#[test]
fn mcp_kg_accepts_graph_wrapper_around_global_options() {
    let (_dir, mut client) = setup();
    let output = run_kg_text(&mut client, "kg graph create wrapper_graph");
    assert!(output.contains("created"), "graph creation: {}", output);

    for script in [
        "kg --event-log graph wrapper_graph stats",
        "kg graph --event-log wrapper_graph stats",
        "kg graph --legacy wrapper_graph stats",
        "kg graph wrapper_graph --legacy stats",
    ] {
        let response = run_kg(&mut client, script);
        assert!(!McpClient::tool_is_error(&response), "script: {script}");
        assert!(McpClient::tool_text(&response).contains("stats"));
    }
}

#[test]
fn mcp_kg_scopes_canonical_list_options() {
    let (_dir, mut client) = setup();
    let output = run_kg_text(&mut client, "kg graph create list_graph");
    assert!(output.contains("created"), "graph creation: {}", output);

    for script in [
        "list -l 5",
        "list -s 2026-01-01",
        "list --limit=5",
        "list -l5",
        "list -s2026-01-01",
    ] {
        let response = run_kg(&mut client, script);
        assert!(McpClient::tool_is_error(&response), "script: {script}");
        assert!(McpClient::tool_text(&response).contains("graph is required"));

        let response = run_kg_with_graph(&mut client, "list_graph", script);
        assert!(!McpClient::tool_is_error(&response), "script: {script}");
    }
}

#[test]
fn mcp_kg_graph_argument_scopes_scl_script() {
    let (_dir, mut client) = setup();
    let output = run_kg_text(&mut client, "kg graph create scoped_graph");
    assert!(output.contains("created"), "graph creation: {}", output);

    let response = run_kg_with_graph(
        &mut client,
        "scoped_graph",
        "add concept:scoped_node --name Scoped",
    );
    assert!(!McpClient::tool_is_error(&response));
    let output = run_kg_text(&mut client, "kg scoped_graph node get concept:scoped_node");
    assert!(output.contains("Scoped"), "scoped graph output: {}", output);

    let response = run_kg_with_graph(&mut client, "scoped_graph", "node find Scoped");
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("scoped_node"));

    let response = run_kg_with_graph(&mut client, "scoped_graph", "kg node find Scoped");
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("scoped_node"));

    let response = run_kg_with_graph(&mut client, "scoped_graph", "find Scoped");
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("scoped_node"));

    for script in [
        "--legacy node find Scoped",
        "use scoped_graph; --legacy node find Scoped",
    ] {
        let response = if script.starts_with("use ") {
            run_kg(&mut client, script)
        } else {
            run_kg_with_graph(&mut client, "scoped_graph", script)
        };
        assert!(McpClient::tool_is_error(&response), "script: {script}");
    }

    for script in [
        "kg scoped_graph node find Scoped --legacy",
        "kg scoped_graph node --legacy find Scoped",
    ] {
        let response = run_kg(&mut client, script);
        assert!(McpClient::tool_is_error(&response), "script: {script}");
    }

    let response = run_kg_with_graph(&mut client, "scoped_graph", "get concept:scoped_node");
    assert!(!McpClient::tool_is_error(&response));
    let structured = response["result"]
        .get("structuredContent")
        .or_else(|| response["result"].get("structured_content"))
        .expect("structured content for SCL get");
    assert!(
        structured.get("requires_feedback").is_none(),
        "removed feedback protocol must not appear in MCP responses: {structured}"
    );

    for script in [
        "kg scoped_graph node find Scoped --event-log",
        "kg scoped_graph --event-log node find Scoped",
    ] {
        let response = run_kg(&mut client, script);
        assert!(!McpClient::tool_is_error(&response), "script: {script}");
        assert!(McpClient::tool_text(&response).contains("scoped_node"));
    }

    let response = run_kg(&mut client, "kg scoped_graph node find -- --event-log");
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("--event-log"));

    let response = run_kg_with_graph(
        &mut client,
        "scoped_graph",
        "kg --event-log node find Scoped",
    );
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("scoped_node"));

    let response = run_kg_with_graph(
        &mut client,
        "scoped_graph",
        "kg scoped_graph node get concept:scoped_node",
    );
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("Scoped"));

    let response = run_kg_with_graph(
        &mut client,
        "other_graph",
        "kg scoped_graph node find Scoped",
    );
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("scoped_node"));

    let response = run_kg_with_graph(
        &mut client,
        "other_graph",
        "kg --event-log scoped_graph node find Scoped",
    );
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("scoped_node"));
}

#[test]
fn mcp_kg_use_persists_across_script_commands() {
    let (_dir, mut client) = setup();
    for graph in ["first_graph", "second_graph"] {
        let output = run_kg_text(&mut client, &format!("kg graph create {graph}"));
        assert!(output.contains("created"), "graph creation: {}", output);
    }

    let response = run_kg(
        &mut client,
        "use first_graph; add concept:first_node --name First\nuse second_graph; add concept:second_node --name Second",
    );
    assert!(!McpClient::tool_is_error(&response));

    let response = run_kg(
        &mut client,
        "use first_graph; kg --event-log node find First",
    );
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("first_node"));

    let response = run_kg(&mut client, "use first_graph; find First");
    assert!(!McpClient::tool_is_error(&response));
    assert!(McpClient::tool_text(&response).contains("first_node"));

    let first = run_kg_text(&mut client, "kg first_graph node get concept:first_node");
    assert!(first.contains("First"), "first graph output: {}", first);
    let second = run_kg_text(&mut client, "kg second_graph node get concept:second_node");
    assert!(second.contains("Second"), "second graph output: {}", second);
}

#[test]
fn mcp_kg_schema_returns_valid_types_and_relations() {
    let (_dir, mut client) = setup();

    let response = client.call_tool("kg_schema", json!({}));

    assert!(
        !McpClient::tool_is_error(&response),
        "kg_schema should not error"
    );

    let text = McpClient::tool_text(&response);

    // Verify key node types are documented
    assert!(
        text.contains("Concept"),
        "text should contain 'Concept' type"
    );
    assert!(
        text.contains("Process"),
        "text should contain 'Process' type"
    );
    assert!(
        text.contains("DataStore"),
        "text should contain 'DataStore' type"
    );

    // Verify key relations are documented
    assert!(text.contains("HAS"), "text should contain HAS relation");
    assert!(
        text.contains("STORED_IN"),
        "text should contain STORED_IN relation"
    );
    assert!(
        text.contains("TRIGGERS"),
        "text should contain TRIGGERS relation"
    );
    assert!(
        text.contains("DEPENDS_ON"),
        "text should contain DEPENDS_ON relation"
    );
}

#[test]
fn mcp_kg_help_returns_content_for_all_domains() {
    let (_dir, mut client) = setup();

    let domains = [
        "node", "edge", "graph", "schema", "kql", "batch", "script", "all",
    ];

    for domain in &domains {
        let response = client.call_tool("kg_help", json!({ "domain": domain }));
        assert!(
            !McpClient::tool_is_error(&response),
            "kg_help('{}') should not error",
            domain
        );

        let text = McpClient::tool_text(&response);
        assert!(
            !text.is_empty(),
            "kg_help('{}') should return non-empty text",
            domain
        );
        assert!(
            !text.to_ascii_lowercase().contains("feedback"),
            "kg_help('{}') must not document removed feedback",
            domain
        );
    }
}

#[test]
fn mcp_kg_script_node_find_on_empty_graph() {
    let (_dir, mut client) = setup();

    // Create a fresh graph
    let output = run_kg_text(&mut client, "kg graph create test_graph");
    assert!(
        output.contains("created"),
        "graph creation should succeed: {}",
        output
    );

    // Find on empty graph — should return 0 results
    let output = run_kg_text(&mut client, "kg test_graph node find \"nonexistent\"");
    assert!(
        !output.contains("ERROR"),
        "find on empty graph should not error: {}",
        output
    );
}

#[test]
fn mcp_kg_script_full_crud_cycle() {
    let (_dir, mut client) = setup();

    // 1. Create graph
    let output = run_kg_text(&mut client, "kg graph create crud_graph");
    assert!(
        output.contains("created"),
        "step 1 — create graph: {}",
        output
    );

    // 2. Add node
    let script = r#"kg crud_graph node add concept:crud_test --type Concept --name "CRUD Test Node" --description "Integration test node" --domain-area testing --provenance U --confidence 0.9 --importance 0.8 --created-at "2026-06-26T12:00:00Z" --source "test fixture""#;
    let output = run_kg_text(&mut client, script);
    assert!(!output.contains("ERROR"), "step 2 — add node: {}", output);

    // 3. Find node — should find our node
    let output = run_kg_text(&mut client, r#"kg crud_graph node find "CRUD Test Node""#);
    assert!(
        output.contains("crud_test"),
        "step 3 — find node should return our node: {}",
        output
    );

    // 4. Modify node
    let output = run_kg_text(
        &mut client,
        r#"kg crud_graph node modify concept:crud_test --name "Modified CRUD Node" --description "Updated description" --domain-area testing --provenance U --confidence 0.95 --importance 0.9 --created-at "2026-06-26T12:00:00Z" --source "test update""#,
    );
    assert!(
        !output.contains("ERROR"),
        "step 4 — modify node: {}",
        output
    );

    // Verify modification by getting the node
    let output = run_kg_text(&mut client, "kg crud_graph node get concept:crud_test");
    assert!(
        output.contains("Modified CRUD Node"),
        "step 4b — verify rename: {}",
        output
    );

    // 5. Remove node
    let output = run_kg_text(&mut client, "kg crud_graph node remove concept:crud_test");
    assert!(
        !output.contains("ERROR"),
        "step 5 — remove node: {}",
        output
    );

    // Verify removal by finding (should be empty)
    let output = run_kg_text(&mut client, r#"kg crud_graph node find "CRUD""#);
    assert!(
        !output.contains("crud_test"),
        "step 5b — verify node removed: {}",
        output
    );
}

#[test]
fn mcp_kg_error_includes_detail_in_message() {
    let (_dir, mut client) = setup();

    // Create a graph first
    let output = run_kg_text(&mut client, "kg graph create error_test");
    assert!(output.contains("created"), "graph creation: {}", output);

    // Try to add a node with importance=8 (invalid — must be 0..1)
    let script = r#"kg error_test node add concept:bad_importance --type Concept --name "Bad" --description "test" --domain-area testing --provenance U --confidence 0.9 --importance 8 --created-at "2026-06-26T12:00:00Z" --source "test""#;
    let response = run_kg(&mut client, script);

    // The tool itself should report isError
    assert!(
        McpClient::tool_is_error(&response),
        "expected error for invalid importance"
    );

    let text = McpClient::tool_text(&response);
    let error_msg = McpClient::get_error_message(&response).unwrap_or(text);

    // The error message should contain the specific validation detail
    // The server formats errors as: "kg command validation error — importance must be in range 0..1, got 8"
    assert!(
        error_msg.contains("importance must be in range"),
        "error message should mention importance range constraint, got: {}",
        error_msg
    );
}

#[test]
fn mcp_find_never_returns_feedback_contract() {
    let (_dir, mut client) = setup();

    // Create graph
    let output = run_kg_text(&mut client, "kg graph create find_graph");
    assert!(output.contains("created"), "graph creation: {}", output);

    // Add a node with a distinctive name (will be exact-match-found)
    let script = r#"kg find_graph node add concept:very_specific --type Concept --name "ultra_specific_thing_xyz_123" --description "Unique test node" --domain-area testing --provenance U --confidence 0.95 --importance 0.9 --created-at "2026-06-26T12:00:00Z" --source "test""#;
    let output = run_kg_text(&mut client, script);
    assert!(!output.contains("ERROR"), "add node: {}", output);

    // Add a second node so total > 1 (avoids total<=1 auto-skip)
    let script = r#"kg find_graph node add concept:other_node --type Concept --name "Some Other Thing" --description "Another node" --domain-area testing --provenance U --confidence 0.5 --importance 0.3 --created-at "2026-06-26T12:00:00Z" --source "test""#;
    let output = run_kg_text(&mut client, script);
    assert!(!output.contains("ERROR"), "add second node: {}", output);

    // Find with exact match on the distinctive name
    // The exact match should produce a high BM25 score (>= 800 threshold)
    let output = run_kg_text(
        &mut client,
        r#"kg --event-log find_graph node find "ultra_specific_thing_xyz_123""#,
    );

    assert!(
        !output.to_ascii_lowercase().contains("feedback"),
        "find must not emit feedback prompts, got:\n{}",
        output
    );
    assert!(
        !output.contains("NUDGE"),
        "find must not emit nudge prompts, got:\n{}",
        output
    );

    // The node should appear in results
    assert!(
        output.contains("very_specific"),
        "find should return our specific node, got:\n{}",
        output
    );
}

#[test]
fn mcp_event_log_records_find_and_get_without_feedback_steps() {
    let (_dir, mut client) = setup();

    let output = run_kg_text(&mut client, "kg graph create event_feedback_graph");
    assert!(output.contains("created"), "graph creation: {}", output);
    for (id, name) in [
        ("concept:event_first", "event_first_match"),
        ("concept:event_second", "event_second_match"),
    ] {
        let script = format!(
            "kg event_feedback_graph node add {id} --type Concept --name \"{name}\" --description \"event feedback test\" --domain-area testing --provenance U --confidence 0.9 --importance 0.8 --created-at \"2026-06-26T12:00:00Z\" --source \"test\""
        );
        let output = run_kg_text(&mut client, &script);
        assert!(!output.contains("ERROR"), "node add: {}", output);
    }

    let response = run_kg(
        &mut client,
        "kg --event-log event_feedback_graph node find event; kg --event-log event_feedback_graph node get concept:event_first",
    );
    assert!(!McpClient::tool_is_error(&response));
    let structured = response["result"]
        .get("structuredContent")
        .or_else(|| response["result"].get("structured_content"))
        .expect("structured content");
    let steps = structured["steps"].as_array().expect("steps");
    assert_eq!(steps.len(), 2);
    assert!(!steps.iter().any(|step| step["kind"] == "passive_feedback"));
    assert!(!steps.iter().any(|step| step["kind"] == "feedback"));
    assert!(structured.get("requires_feedback").is_none());
}

#[test]
fn mcp_canonical_quality_review_matches_cli_json() {
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path();
    run_kg_cli(cwd, &["create", "review_parity"]);
    add_review_node(cwd, "review_parity", "concept:alpha", "Alpha", "");
    add_review_node(
        cwd,
        "review_parity",
        "concept:expired",
        "Expired",
        "2026-04-01",
    );
    run_kg_cli(
        cwd,
        &[
            "graph",
            "review_parity",
            "edge",
            "add",
            "concept:alpha",
            "HAS",
            "concept:expired",
        ],
    );

    let cli_json = run_kg_cli(
        cwd,
        &[
            "graph",
            "review_parity",
            "quality",
            "review",
            "--as-of",
            "2026-05-01T00:00:00Z",
            "--limit",
            "100",
            "--json",
        ],
    );

    let mut client = McpClient::spawn(cwd);
    let response = run_kg(
        &mut client,
        "kg review_parity quality review --as-of 2026-05-01T00:00:00Z --limit 100 --json",
    );
    assert!(
        !McpClient::tool_is_error(&response),
        "review step failed: {:?}",
        response
    );
    let structured = response["result"]
        .get("structuredContent")
        .or_else(|| response["result"].get("structured_content"))
        .expect("structured content");
    let steps = structured["steps"].as_array().expect("steps");
    let step = steps.first().expect("review step");
    assert_eq!(step["ok"], true, "{step:#}");
    assert_eq!(step["data"]["kind"], "review", "{step:#}");

    let cli_value: Value = serde_json::from_str(&cli_json).expect("cli json");
    // The acceptance asserts on native typed findings, not a JSON string in
    // `stdout`; CLI JSON and the structured report carry the same data.
    let typed = &step["data"]["report"];
    assert_eq!(typed, &cli_value, "CLI and typed MCP review differ");
    assert!(typed["total_findings"].as_u64().expect("total") > 0);
    assert_eq!(
        typed["findings"][0]["code"].as_str(),
        Some("EXPIRED_VALIDITY")
    );
}
