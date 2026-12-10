//! CLI/MCP parity and typed application-contract tests.
//!
//! These drive the real CLI binary and a real `kg-mcp` stdio child so the
//! shared boundary is verified end to end, not only through unit tests.

mod common;

use std::process::Command;

use common::mcp::{
    McpClient, graph_path, run_kg, run_kg_cli, run_kg_text, run_kg_with_graph, setup,
};
use serde_json::{Value, json};

fn add_node_args(id: &str, name: &str, description: &str) -> Vec<String> {
    vec![
        "node".to_owned(),
        "add".to_owned(),
        id.to_owned(),
        "--type".to_owned(),
        "Concept".to_owned(),
        "--name".to_owned(),
        name.to_owned(),
        "--description".to_owned(),
        description.to_owned(),
        "--domain-area".to_owned(),
        "parity".to_owned(),
        "--provenance".to_owned(),
        "U".to_owned(),
        "--confidence".to_owned(),
        "0.9".to_owned(),
        "--importance".to_owned(),
        "0.8".to_owned(),
        "--created-at".to_owned(),
        "2026-01-01T00:00:00Z".to_owned(),
        "--source".to_owned(),
        "DOC docs/parity.md".to_owned(),
    ]
}

fn run_cli(cwd: &std::path::Path, args: &[String]) -> String {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_kg_cli(cwd, &refs)
}

fn run_cli_failure(cwd: &std::path::Path, args: &[String]) -> String {
    let output = Command::new(std::env!("CARGO_BIN_EXE_kg"))
        .current_dir(cwd)
        .env("HOME", cwd)
        .args(args)
        .output()
        .expect("run kg cli");
    assert!(!output.status.success(), "expected failure for {args:?}");
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn step_ok(response: &Value, index: usize) -> &Value {
    let steps = McpClient::structured_content(response)
        .and_then(|value| value["steps"].as_array())
        .expect("structured steps");
    let step = steps.get(index).expect("step");
    assert_eq!(step["status"], "ok", "{step:#}");
    step
}

fn step_error(response: &Value, index: usize) -> &Value {
    let steps = McpClient::structured_content(response)
        .and_then(|value| value["steps"].as_array())
        .expect("structured steps");
    let step = steps.get(index).expect("step");
    assert_eq!(step["status"], "error", "{step:#}");
    assert_eq!(step["ok"], false);
    &step["error"]
}

#[test]
fn find_get_and_stats_results_match_between_cli_and_mcp() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "parity".to_owned()]);
    run_cli(cwd, &{
        let mut args = vec!["graph".to_owned(), "parity".to_owned()];
        args.extend(add_node_args(
            "concept:refrigerator",
            "Refrigerator",
            "keeps food cold",
        ));
        args
    });
    run_cli(cwd, &{
        let mut args = vec!["graph".to_owned(), "parity".to_owned()];
        args.extend(add_node_args(
            "concept:compressor",
            "Compressor",
            "pumps refrigerant",
        ));
        args
    });

    let cli_json = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "parity".to_owned(),
            "node".to_owned(),
            "find".to_owned(),
            "refrigerator".to_owned(),
            "--json".to_owned(),
        ],
    );
    let response = run_kg_with_graph(&mut client, "parity", "node find refrigerator --json");
    assert!(!McpClient::tool_is_error(&response));
    let step = step_ok(&response, 0);
    assert_eq!(step["stdout"].as_str().expect("stdout"), cli_json);
    assert_eq!(step["data"]["kind"], "find");
    assert_eq!(step["graph"], "parity");

    let cli_find: Value = serde_json::from_str(&cli_json).expect("cli find json");
    let mcp_find = &step["data"]["queries"][0];
    assert_eq!(
        mcp_find["total"].as_u64().expect("total"),
        cli_find["queries"][0]["count"].as_u64().expect("count")
    );
    let cli_ids: Vec<&str> = cli_find["queries"][0]["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .map(|node| node["node"]["id"].as_str().expect("id"))
        .collect();
    let mcp_ids: Vec<&str> = mcp_find["nodes"]
        .as_array()
        .expect("typed nodes")
        .iter()
        .map(|node| node["id"].as_str().expect("id"))
        .collect();
    assert_eq!(mcp_ids, cli_ids, "ordered find IDs must match");
    let cli_scores: Vec<i64> = cli_find["queries"][0]["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .map(|node| node["score"].as_i64().expect("score"))
        .collect();
    let mcp_scores: Vec<i64> = mcp_find["nodes"]
        .as_array()
        .expect("typed nodes")
        .iter()
        .map(|node| node["score"].as_i64().expect("score"))
        .collect();
    assert_eq!(mcp_scores, cli_scores, "scores must match");

    let cli_get = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "parity".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:refrigerator".to_owned(),
            "--json".to_owned(),
        ],
    );
    let response = run_kg_with_graph(
        &mut client,
        "parity",
        "node get concept:refrigerator --json",
    );
    let step = step_ok(&response, 0);
    assert_eq!(step["stdout"].as_str().expect("stdout"), cli_get);
    assert_eq!(step["data"]["kind"], "get");
    let cli_get: Value = serde_json::from_str(&cli_get).expect("cli get json");
    assert_eq!(step["data"]["node"], cli_get["node"]);

    let cli_stats = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "parity".to_owned(),
            "stats".to_owned(),
            "--by-type".to_owned(),
            "--by-relation".to_owned(),
        ],
    );
    let response = run_kg_with_graph(&mut client, "parity", "kg stats --by-type --by-relation");
    let step = step_ok(&response, 0);
    assert_eq!(step["stdout"].as_str().expect("stdout"), cli_stats);
    assert_eq!(step["data"]["kind"], "stats");
    assert_eq!(step["data"]["nodes"], 2);
    assert_eq!(step["data"]["by_type"]["Concept"], 2);
}

#[test]
fn equivalent_mutations_match_between_cli_and_mcp() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    for graph in ["cli_mut", "mcp_mut"] {
        run_cli(cwd, &["create".to_owned(), graph.to_owned()]);
    }

    let cli_args = {
        let mut args = vec!["graph".to_owned(), "cli_mut".to_owned()];
        args.extend(add_node_args("concept:alpha", "Alpha", "shared node"));
        args
    };
    run_cli(cwd, &cli_args);

    let script = concat!(
        "kg graph mcp_mut node add concept:alpha --type Concept --name Alpha ",
        "--description \"shared node\" --domain-area parity --provenance U ",
        "--confidence 0.9 --importance 0.8 --created-at 2026-01-01T00:00:00Z ",
        "--source \"DOC docs/parity.md\""
    );
    let response = run_kg_with_graph(&mut client, "mcp_mut", script);
    assert!(!McpClient::tool_is_error(&response), "{response:#}");
    let step = step_ok(&response, 0);
    assert_eq!(step["data"]["kind"], "mutation");
    assert_eq!(step["data"]["kind"], "mutation");
    assert_eq!(step["data"]["changed_ids"][0], "concept:alpha");
    assert_eq!(step["data"]["commit"]["status"], "committed");

    let cli_get = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "cli_mut".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:alpha".to_owned(),
            "--json".to_owned(),
        ],
    );
    let mcp_get = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "mcp_mut".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:alpha".to_owned(),
            "--json".to_owned(),
        ],
    );
    assert_eq!(
        serde_json::from_str::<Value>(&cli_get).expect("cli json"),
        serde_json::from_str::<Value>(&mcp_get).expect("mcp json")
    );
}

#[test]
fn missing_node_and_invalid_flag_have_identical_typed_categories() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "errors".to_owned()]);

    let cli_stderr = run_cli_failure(
        cwd,
        &[
            "graph".to_owned(),
            "errors".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:missing".to_owned(),
        ],
    );
    assert!(cli_stderr.contains("node not found: concept:missing"));
    let response = run_kg_with_graph(&mut client, "errors", "node get concept:missing");
    assert!(McpClient::tool_is_error(&response));
    let error = step_error(&response, 0);
    assert_eq!(error["code"], "not_found");
    assert!(
        error["message"]
            .as_str()
            .expect("message")
            .contains("node not found")
    );

    let cli_stderr = run_cli_failure(
        cwd,
        &[
            "graph".to_owned(),
            "errors".to_owned(),
            "node".to_owned(),
            "find".to_owned(),
            "query".to_owned(),
            "--bogus".to_owned(),
        ],
    );
    assert!(cli_stderr.contains("unexpected argument"));
    let response = run_kg_with_graph(&mut client, "errors", "node find query --bogus");
    assert!(McpClient::tool_is_error(&response));
    let error = step_error(&response, 0);
    assert_eq!(error["code"], "invalid_argument");
    assert!(
        error["message"]
            .as_str()
            .expect("message")
            .contains("unexpected argument")
    );
}

#[test]
fn unicode_validation_error_remains_valid_utf8() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "unicode".to_owned()]);

    let long_source = format!("CONVERSATION ŹRÓDŁO-{}", "ą".repeat(200));
    let script = format!("add concept:unicode_bad --name \"Źle\" --source \"{long_source}\"");
    let response = run_kg_with_graph(&mut client, "unicode", &script);
    assert!(McpClient::tool_is_error(&response), "{response:#}");
    let error = step_error(&response, 0);
    assert_eq!(error["code"], "validation");
    let message = error["message"].as_str().expect("message");
    assert!(message.contains("ŹRÓDŁO"));
    assert!(message.contains('ą'));
}

#[test]
fn strict_stops_after_failure_and_best_effort_continues() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    for graph in ["best_effort_graph", "strict_graph"] {
        run_cli(cwd, &["create".to_owned(), graph.to_owned()]);
    }

    let script = concat!(
        "add concept:first --name First --description first \
         --domain-area parity --provenance U --confidence 0.9 --importance 0.8 \
         --source \"DOC docs/parity.md\"\n",
        "add concept:bad --name Bad --description bad \
         --domain-area parity --provenance U --confidence 0.9 --importance 9 \
         --source \"DOC docs/parity.md\"\n",
        "add concept:third --name Third --description third \
         --domain-area parity --provenance U --confidence 0.9 --importance 0.7 \
         --source \"DOC docs/parity.md\""
    );

    let best = run_kg_with_graph(&mut client, "best_effort_graph", script);
    assert!(McpClient::tool_is_error(&best));
    let steps = McpClient::structured_content(&best)
        .and_then(|value| value["steps"].as_array())
        .expect("steps");
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0]["ok"], true);
    assert_eq!(steps[1]["status"], "error");
    assert_eq!(steps[2]["ok"], true);
    let third = run_kg_with_graph(&mut client, "best_effort_graph", "get concept:third");
    assert!(!McpClient::tool_is_error(&third));

    let strict = client.call_tool(
        "kg",
        json!({ "graph": "strict_graph", "mode": "strict", "script": script }),
    );
    assert!(McpClient::tool_is_error(&strict));
    let steps = McpClient::structured_content(&strict)
        .and_then(|value| value["steps"].as_array())
        .expect("steps");
    assert_eq!(steps.len(), 2, "strict must stop before the third command");
    assert_eq!(steps[0]["ok"], true);
    assert_eq!(steps[1]["status"], "error");
    assert_eq!(steps[1]["error"]["code"], "validation");

    let missing = run_kg_with_graph(&mut client, "strict_graph", "get concept:third");
    assert!(McpClient::tool_is_error(&missing));
    let first = run_kg_with_graph(&mut client, "strict_graph", "get concept:first");
    assert!(
        !McpClient::tool_is_error(&first),
        "prior commit must survive"
    );
}

#[test]
fn explicit_graph_prefix_is_temporary_and_scope_does_not_leak() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    for graph in ["alpha", "beta"] {
        run_cli(cwd, &["create".to_owned(), graph.to_owned()]);
    }

    let script = concat!(
        "kg beta node add concept:beta_node --type Concept --name \"Beta Node\" \
         --description beta --domain-area parity --provenance U --confidence 0.9 \
         --importance 0.8 --created-at 2026-01-01T00:00:00Z --source \"DOC docs/parity.md\"\n",
        "add concept:alpha_node --name \"Alpha Node\" --description alpha \
         --domain-area parity --provenance U --confidence 0.9 --importance 0.8 \
         --source \"DOC docs/parity.md\"\n",
        "get concept:alpha_node"
    );
    let response = run_kg_with_graph(&mut client, "alpha", script);
    assert!(!McpClient::tool_is_error(&response), "{response:#}");
    let steps = McpClient::structured_content(&response)
        .and_then(|value| value["steps"].as_array())
        .expect("steps");
    assert_eq!(steps[0]["graph"], "beta");
    assert_eq!(steps[1]["graph"], "alpha");
    assert_eq!(steps[2]["graph"], "alpha");
    assert!(
        steps[2]["stdout"]
            .as_str()
            .expect("stdout")
            .contains("Alpha Node")
    );

    let beta_has_it = run_kg_with_graph(&mut client, "beta", "get concept:beta_node");
    assert!(!McpClient::tool_is_error(&beta_has_it));
    let alpha_lacks_it = run_kg_with_graph(&mut client, "alpha", "get concept:beta_node");
    assert!(McpClient::tool_is_error(&alpha_lacks_it));

    // A later request must not inherit this request's `use` or explicit scope.
    let no_graph = run_kg(&mut client, "get concept:alpha_node");
    assert!(McpClient::tool_is_error(&no_graph));
    assert_eq!(
        step_error(&no_graph, 0)["code"],
        "graph_required",
        "scope must not leak across requests"
    );
}

#[test]
fn missing_graph_is_rejected_without_mutation() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "guarded".to_owned()]);
    let before = std::fs::read(graph_path(cwd, "guarded")).expect("graph bytes");

    let response = run_kg(
        &mut client,
        "add concept:no_scope --name NoScope --description nope",
    );
    assert!(McpClient::tool_is_error(&response));
    assert_eq!(step_error(&response, 0)["code"], "graph_required");
    let after = std::fs::read(graph_path(cwd, "guarded")).expect("graph bytes");
    assert_eq!(before, after, "a graph-required failure must not mutate");
}

#[test]
fn malformed_quoting_is_a_typed_step_error() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "quoting".to_owned()]);

    let response = run_kg_with_graph(&mut client, "quoting", "find \"unterminated");
    assert!(McpClient::tool_is_error(&response));
    let error = step_error(&response, 0);
    assert_eq!(error["code"], "invalid_argument");
    assert!(
        error["message"]
            .as_str()
            .expect("message")
            .contains("unterminated")
    );
}

#[test]
fn tools_help_and_schema_describe_the_active_interface() {
    let (_dir, mut client) = setup();

    let tools = client.list_tools();
    let tools = tools["result"]["tools"].as_array().expect("tools");
    let mut names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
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

    let schema = client.call_tool("kg_schema", json!({}));
    assert!(!McpClient::tool_is_error(&schema));
    let structured = McpClient::structured_content(&schema).expect("structured schema");
    let schema_text = McpClient::tool_text(&schema);
    for node_type in structured["valid_node_types"]
        .as_array()
        .expect("valid node types")
    {
        let node_type = node_type.as_str().expect("node type");
        assert!(
            schema_text.contains(node_type),
            "schema text must list {node_type}"
        );
    }
    for relation in structured["valid_relations"]
        .as_array()
        .expect("valid relations")
    {
        let relation = relation.as_str().expect("relation");
        assert!(
            schema_text.contains(relation),
            "schema text must list {relation}"
        );
    }

    let help = client.call_tool("kg_help", json!({ "domain": "schema" }));
    assert!(!McpClient::tool_is_error(&help));
    assert!(McpClient::tool_text(&help).contains("kg_schema"));
}

#[test]
fn mcp_preserves_committed_step_after_later_failure() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "partial".to_owned()]);

    let script = concat!(
        "add concept:kept --name Kept --description kept \
         --domain-area parity --provenance U --confidence 0.9 --importance 0.8 \
         --source \"DOC docs/parity.md\"\n",
        "get concept:does_not_exist"
    );
    let response = run_kg_with_graph(&mut client, "partial", script);
    assert!(McpClient::tool_is_error(&response));
    let steps = McpClient::structured_content(&response)
        .and_then(|value| value["steps"].as_array())
        .expect("steps");
    assert_eq!(steps[0]["commit"]["status"], "committed");
    assert_eq!(steps[1]["status"], "error");
    let kept = run_kg_text(&mut client, "kg partial node get concept:kept");
    assert!(kept.contains("Kept"));
}

/// Two concurrent Rust API requests: one opts into the event log, the other
/// does not. With request-scoped context each keeps its own setting; no
/// process environment or global atomic is mutated.
#[test]
fn concurrent_requests_keep_their_own_event_log_setting() {
    use std::ffi::OsString;
    use std::sync::{Arc, Barrier};

    fn s(value: &str) -> OsString {
        OsString::from(value)
    }

    // Isolate the graph root (`$HOME/.kg/graphs`) for this in-process test.
    struct HomeGuard(Option<OsString>);
    impl Drop for HomeGuard {
        fn drop(&mut self) {
            // SAFETY: test-only, guarded by the single test that reads HOME
            // in-process; other tests spawn children whose HOME is set
            // explicitly and are unaffected by the parent value.
            unsafe {
                match &self.0 {
                    Some(value) => std::env::set_var("HOME", value),
                    None => std::env::remove_var("HOME"),
                }
            }
        }
    }

    let home = tempfile::tempdir().expect("tempdir home");
    let previous_home = std::env::var_os("HOME");
    unsafe { std::env::set_var("HOME", home.path()) };
    let _guard = HomeGuard(previous_home);
    let cwd = home.path();

    for name in ["a", "b"] {
        kg::run_typed(vec![s("kg"), s("create"), s(name)], cwd).expect("create graph");
    }

    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    {
        let barrier = barrier.clone();
        let cwd = cwd.to_path_buf();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            kg::run_typed(
                vec![
                    s("kg"),
                    s("--event-log"),
                    s("graph"),
                    s("a"),
                    s("node"),
                    s("add"),
                    s("concept:alpha"),
                    s("--type"),
                    s("Concept"),
                    s("--name"),
                    s("Alpha"),
                ],
                &cwd,
            )
            .map(|_| ())
        }));
    }
    {
        let barrier = barrier.clone();
        let cwd = cwd.to_path_buf();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            kg::run_typed(
                vec![
                    s("kg"),
                    s("graph"),
                    s("b"),
                    s("node"),
                    s("add"),
                    s("concept:beta"),
                    s("--type"),
                    s("Concept"),
                    s("--name"),
                    s("Beta"),
                ],
                &cwd,
            )
            .map(|_| ())
        }));
    }
    for handle in handles {
        handle.join().expect("thread").expect("command ok");
    }

    let log_a = cwd.join(".kg/cache/a.kg.event.log");
    let log_b = cwd.join(".kg/cache/b.kg.event.log");
    assert!(
        log_a.exists(),
        "the request with --event-log must write its own log"
    );
    assert!(
        !log_b.exists(),
        "a request without --event-log must not inherit the setting"
    );
}

/// A `durability_uncertain` mutation is an executed mutation with an explicit
/// status and warning. The script stops in either mode, the primary write is
/// preserved (never rolled back), and later steps are not attempted.
#[test]
fn uncertain_durability_stops_the_script_and_preserves_writes() {
    let (dir, mut client) = common::mcp::setup_with_env(&[("KG_FAULT_INJECT", "dir_sync")]);
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "uncertain".to_owned()]);
    // A node that committed before the uncertain step must survive.
    run_cli(cwd, &{
        let mut args = vec!["graph".to_owned(), "uncertain".to_owned()];
        args.extend(add_node_args("concept:prior", "Prior", "committed before"));
        args
    });

    let add = |id: &str, name: &str| {
        format!(
            "add {id} --name \"{name}\" --description desc \
             --domain-area parity --provenance U --confidence 0.9 --importance 0.8 \
             --source \"DOC docs/parity.md\""
        )
    };
    let script = format!(
        "{}\n{}\n{}",
        add("concept:first", "First"),
        add("concept:second", "Second"),
        add("concept:third", "Third")
    );

    let response = run_kg_with_graph(&mut client, "uncertain", &script);
    assert!(McpClient::tool_is_error(&response), "{response:#}");
    let steps = McpClient::structured_content(&response)
        .and_then(|value| value["steps"].as_array())
        .expect("steps");
    assert_eq!(
        steps.len(),
        1,
        "uncertainty must stop the script before later steps: {response:#}"
    );
    assert_eq!(steps[0]["commit"]["status"], "durability_uncertain");
    assert_eq!(steps[0]["status"], "error");
    assert_eq!(steps[0]["error"]["code"], "durability_uncertain");
    assert!(
        !steps[0]["commit"]["warnings"]
            .as_array()
            .expect("warnings")
            .is_empty(),
        "uncertainty must carry a coded warning"
    );

    // The primary write executed and persisted; later steps never ran.
    let first = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "uncertain".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:first".to_owned(),
            "--json".to_owned(),
        ],
    );
    assert!(first.contains("First"));
    let prior = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "uncertain".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:prior".to_owned(),
            "--json".to_owned(),
        ],
    );
    assert!(prior.contains("Prior"));
    run_cli_failure(
        cwd,
        &[
            "graph".to_owned(),
            "uncertain".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:third".to_owned(),
        ],
    );
}

/// Create, merge and imports return a typed mutation with a target, additive
/// counts, commit status and warnings instead of a JSON string in text.
#[test]
fn typed_transfer_mutations_expose_target_counts_and_status() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    for graph in ["src", "dst"] {
        run_cli(cwd, &["create".to_owned(), graph.to_owned()]);
    }
    run_cli(cwd, &{
        let mut args = vec!["graph".to_owned(), "src".to_owned()];
        args.extend(add_node_args("concept:imported", "Imported", "from src"));
        args
    });

    let created = run_kg(&mut client, "kg create fresh");
    let step = step_ok(&created, 0);
    assert_eq!(step["data"]["kind"], "mutation");
    assert_eq!(step["data"]["operation"], "graph_create");
    assert!(
        step["data"]["target"]
            .as_str()
            .expect("target")
            .contains("fresh")
    );
    assert_eq!(step["data"]["commit"]["status"], "committed");

    let merged = run_kg(&mut client, "kg merge dst src");
    let step = step_ok(&merged, 0);
    assert_eq!(step["data"]["kind"], "mutation");
    assert_eq!(step["data"]["operation"], "graph_merge");
    assert_eq!(step["data"]["target"], "dst");
    assert!(step["data"]["counts"]["added"].as_u64().unwrap_or(0) >= 1);
    assert_eq!(step["data"]["commit"]["status"], "committed");

    // The merged node really landed in the target graph.
    let dst = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "dst".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:imported".to_owned(),
            "--json".to_owned(),
        ],
    );
    assert!(dst.contains("Imported"));
}

/// Review returns native typed findings (not a JSON string in text) and the
/// CLI JSON and MCP structured `report` carry the same semantic data.
#[test]
fn review_is_typed_native_data_matching_cli_json() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "review".to_owned()]);
    run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "review".to_owned(),
            "node".to_owned(),
            "add".to_owned(),
            "concept:incomplete".to_owned(),
            "--type".to_owned(),
            "Concept".to_owned(),
            "--name".to_owned(),
            "Incomplete".to_owned(),
        ],
    );

    let cli_json = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "review".to_owned(),
            "quality".to_owned(),
            "review".to_owned(),
            "--as-of".to_owned(),
            "2026-01-02T00:00:00Z".to_owned(),
            "--limit".to_owned(),
            "50".to_owned(),
            "--json".to_owned(),
        ],
    );
    let response = run_kg_with_graph(
        &mut client,
        "review",
        "quality review --as-of 2026-01-02T00:00:00Z --limit 50 --json",
    );
    let step = step_ok(&response, 0);
    assert_eq!(step["data"]["kind"], "review");
    assert_eq!(step["stdout"].as_str().expect("stdout"), cli_json);
    let cli: Value = serde_json::from_str(&cli_json).expect("cli review json");
    let report = &step["data"]["report"];
    assert_eq!(report["total_findings"], cli["total_findings"]);
    assert!(report["findings"].is_array());
    assert!(!report["findings"].as_array().expect("findings").is_empty());
}

/// Baseline and quality sub-reports expose native structured data over MCP,
/// never a JSON string inside `text`, while CLI stdout stays byte-identical.
#[test]
fn baseline_and_quality_reports_are_typed_machine_data() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "reports".to_owned()]);
    run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "reports".to_owned(),
            "node".to_owned(),
            "add".to_owned(),
            "concept:incomplete".to_owned(),
            "--type".to_owned(),
            "Concept".to_owned(),
            "--name".to_owned(),
            "Incomplete".to_owned(),
        ],
    );

    let baseline = run_kg_with_graph(&mut client, "reports", "baseline --json");
    let step = step_ok(&baseline, 0);
    assert_eq!(step["data"]["kind"], "machine");
    assert_eq!(step["data"]["value"]["graph"], "reports");
    assert!(step["data"]["value"].is_object());
    let cli_baseline = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "reports".to_owned(),
            "baseline".to_owned(),
            "--json".to_owned(),
        ],
    );
    assert_eq!(step["stdout"].as_str().expect("stdout"), cli_baseline);

    let quality = run_kg_with_graph(&mut client, "reports", "quality missing-facts --json");
    let step = step_ok(&quality, 0);
    assert_eq!(step["data"]["kind"], "machine");
    assert!(step["data"]["value"]["total"].as_u64().unwrap_or(0) >= 1);
    let cli_quality = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "reports".to_owned(),
            "quality".to_owned(),
            "missing-facts".to_owned(),
            "--json".to_owned(),
        ],
    );
    assert_eq!(step["stdout"].as_str().expect("stdout"), cli_quality);
}

/// Explicit match modes are served by the shared search session, exposed as
/// native typed data over MCP, while the default `find` shape is unchanged.
#[test]
fn explicit_match_mode_is_typed_and_default_find_is_unchanged() {
    let (dir, mut client) = setup();
    let cwd = dir.path();
    run_cli(cwd, &["create".to_owned(), "search".to_owned()]);
    for (id, name) in [
        ("concept:a", "HTTP 401 Unauthorized"),
        ("concept:b", "HTTP 403 Forbidden"),
        ("concept:c", "HTTP authentication"),
    ] {
        let mut args = vec!["graph".to_owned(), "search".to_owned()];
        args.extend(add_node_args(id, name, "text"));
        run_cli(cwd, &args);
    }

    // Default find keeps its original shape and kind.
    let default = run_kg_with_graph(&mut client, "search", "node find HTTP --json");
    let step = step_ok(&default, 0);
    assert_eq!(step["data"]["kind"], "find");

    // Explicit ALL mode is served by the shared search session.
    let cli_json = run_cli(
        cwd,
        &[
            "graph".to_owned(),
            "search".to_owned(),
            "node".to_owned(),
            "find".to_owned(),
            "HTTP 401".to_owned(),
            "--match".to_owned(),
            "all".to_owned(),
            "--json".to_owned(),
        ],
    );
    let response = run_kg_with_graph(
        &mut client,
        "search",
        "node find \"HTTP 401\" --match all --json",
    );
    let step = step_ok(&response, 0);
    assert_eq!(step["data"]["kind"], "search");
    assert_eq!(step["stdout"].as_str().expect("stdout"), cli_json);
    let value: Value = serde_json::from_str(&cli_json).expect("cli search json");
    assert_eq!(value["pages"][0]["returned"], 1);
    assert_eq!(value["pages"][0]["hits"][0]["id"], "concept:a");
    assert_eq!(
        step["data"]["response"]["pages"][0]["hits"][0]["id"],
        "concept:a"
    );
}
