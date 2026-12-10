//! Configured MCP instance default graph (sprint-014-story-default-graph).
//!
//! Real stdio tests against `kg-mcp`: the instance default is resolved once
//! at startup (`--graph` > `KG_DEFAULT_GRAPH` > nearest `.kg.toml`
//! `default_graph`), supplies the initial scope for graphless requests, and
//! never leaks across requests or instances. Fixture graph bytes are hashed
//! (compared) around reads and writes to prove the correct target changed
//! and the non-target did not.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::mcp::{
    DEFAULT_REQUEST_TIMEOUT, McpClient, SpawnOptions, create_graph, graph_path, run_kg,
    run_kg_with_graph,
};
use serde_json::{Value, json};
use tempfile::TempDir;

fn steps(response: &Value) -> Vec<Value> {
    McpClient::structured_content(response)
        .expect("structuredContent")
        .get("steps")
        .and_then(Value::as_array)
        .expect("steps array")
        .clone()
}

fn assert_step_ok(response: &Value, index: usize) {
    let all = steps(response);
    let step = all
        .get(index)
        .unwrap_or_else(|| panic!("step {index} missing in {} steps: {response}", all.len()));
    assert_eq!(step["ok"], true, "step {index} should succeed: {step}");
}

fn assert_step_error(response: &Value, index: usize, code: &str) -> Value {
    let all = steps(response);
    let step = all
        .get(index)
        .unwrap_or_else(|| panic!("step {index} missing in {} steps: {response}", all.len()));
    assert_eq!(step["ok"], false, "step {index} should fail: {step}");
    assert_eq!(
        step["error"]["code"], code,
        "step {index} error code: {}",
        step["error"]
    );
    step["error"].clone()
}

fn spawn(home: &Path, cwd: &Path, options: SpawnOptions) -> McpClient {
    let options = SpawnOptions {
        home: Some(home.to_path_buf()),
        ..options
    };
    McpClient::spawn_with_options(cwd, DEFAULT_REQUEST_TIMEOUT, &options)
}

fn plain(home: &Path) -> McpClient {
    spawn(home, home, SpawnOptions::default())
}

/// Create graphs `alpha`/`beta`/`gamma` (when listed) each holding one
/// marker node `concept:<graph>_marker`, through a default-free client.
fn fixture_with_graphs(graphs: &[&str]) -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("temp dir");
    let home = dir.path().to_path_buf();
    let mut client = plain(&home);
    for graph in graphs {
        create_graph(&mut client, graph);
        let script = format!("add concept:{graph}_marker --name \"{graph} Marker\"");
        let response = run_kg_with_graph(&mut client, graph, &script);
        assert!(
            !McpClient::tool_is_error(&response),
            "fixture add on {graph} failed: {}",
            McpClient::tool_text(&response)
        );
    }
    drop(client);
    (dir, home)
}

fn graph_bytes(home: &Path, graph: &str) -> Vec<u8> {
    std::fs::read(graph_path(home, graph)).expect("graph bytes")
}

fn call(client: &mut McpClient, script: &str, extra: Value) -> Value {
    let mut arguments = json!({ "script": script, "response_mode": "legacy" });
    arguments
        .as_object_mut()
        .expect("arguments object")
        .extend(extra.as_object().expect("extra object").clone());
    client.call_tool("kg", arguments)
}

#[test]
fn flag_beats_env_beats_config_for_graphless_requests() {
    let (_dir, home) = fixture_with_graphs(&["alpha", "beta", "gamma"]);
    std::fs::write(home.join(".kg.toml"), "default_graph = \"alpha\"\n").expect("write config");

    // --graph gamma wins over env beta and config alpha.
    let mut by_flag = spawn(
        &home,
        &home,
        SpawnOptions {
            args: vec!["--graph".to_owned(), "gamma".to_owned()],
            envs: vec![("KG_DEFAULT_GRAPH".to_owned(), "beta".to_owned())],
            ..SpawnOptions::default()
        },
    );
    let response = run_kg(&mut by_flag, "get concept:gamma_marker");
    assert_step_ok(&response, 0);
    let response = run_kg(&mut by_flag, "get concept:beta_marker");
    assert_step_error(&response, 0, "not_found");
    drop(by_flag);

    // Without the flag, env beta wins over config alpha.
    let mut by_env = spawn(
        &home,
        &home,
        SpawnOptions::with_env("KG_DEFAULT_GRAPH", "beta"),
    );
    let response = run_kg(&mut by_env, "get concept:beta_marker");
    assert_step_ok(&response, 0);
    let response = run_kg(&mut by_env, "get concept:alpha_marker");
    assert_step_error(&response, 0, "not_found");
    drop(by_env);

    // Without flag or env, the config default alpha applies.
    let mut by_config = plain(&home);
    let response = run_kg(&mut by_config, "get concept:alpha_marker");
    assert_step_ok(&response, 0);
}

#[test]
fn env_default_works_without_any_config() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);
    // The fixture may persist a sidecar .kg.toml (user_short_uid); what
    // matters is that no config supplies a default_graph.
    let config_path = home.join(".kg.toml");
    if config_path.exists() {
        let raw = std::fs::read_to_string(&config_path).expect("read config");
        assert!(
            !raw.contains("default_graph"),
            "fixture config must not set a default: {raw}"
        );
    }

    let mut client = spawn(
        &home,
        &home,
        SpawnOptions::with_env("KG_DEFAULT_GRAPH", "alpha"),
    );
    let response = run_kg(&mut client, "get concept:alpha_marker");
    assert_step_ok(&response, 0);
    assert_eq!(steps(&response)[0]["graph"], "alpha");
}

#[test]
fn nearest_config_shadows_home_config_for_nested_startup_cwd() {
    let (_dir, home) = fixture_with_graphs(&["host_g", "proj_g"]);
    let project = home.join("work").join("eyg");
    let sub = project.join("src").join("deep");
    std::fs::create_dir_all(&sub).expect("nested project dirs");
    std::fs::write(home.join(".kg.toml"), "default_graph = \"host_g\"\n")
        .expect("write home config");
    std::fs::write(project.join(".kg.toml"), "default_graph = \"proj_g\"\n")
        .expect("write project config");

    // Startup in HOME sees the host default.
    let mut at_home = plain(&home);
    let response = run_kg(&mut at_home, "get concept:host_g_marker");
    assert_step_ok(&response, 0);
    drop(at_home);

    // Startup in a nested project directory sees the nearer project config.
    let mut nested = spawn(&home, &sub, SpawnOptions::default());
    let response = run_kg(&mut nested, "get concept:proj_g_marker");
    assert_step_ok(&response, 0);
    let response = run_kg(&mut nested, "get concept:host_g_marker");
    assert_step_error(&response, 0, "not_found");

    // An explicit graph argument still overrides the project default.
    let response = run_kg_with_graph(&mut nested, "host_g", "get concept:host_g_marker");
    assert_step_ok(&response, 0);
}

#[test]
fn omitted_graph_works_for_scl_and_canonical_fragment() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);
    let mut client = spawn(&home, &home, SpawnOptions::with_graph("alpha"));

    let before = graph_bytes(&home, "alpha");

    for script in [
        "get concept:alpha_marker",
        "node get concept:alpha_marker",
        "stats",
        "node find alpha",
    ] {
        let response = run_kg(&mut client, script);
        assert!(
            !McpClient::tool_is_error(&response),
            "script {script:?} failed: {}",
            McpClient::tool_text(&response)
        );
        assert_step_ok(&response, 0);
    }

    assert_eq!(
        graph_bytes(&home, "alpha"),
        before,
        "pure reads must not rewrite the graph file"
    );
}

#[test]
fn use_and_per_line_override_do_not_leak_into_next_request() {
    let (_dir, home) = fixture_with_graphs(&["alpha", "beta"]);
    let mut client = spawn(&home, &home, SpawnOptions::with_graph("alpha"));

    // Explicit canonical prefix applies to that line only; the following
    // graphless line falls back to the instance default (alpha), not beta.
    let response = run_kg(
        &mut client,
        "graph beta node get concept:beta_marker; get concept:alpha_marker",
    );
    assert_step_ok(&response, 0);
    assert_step_ok(&response, 1);

    // `use` changes the scope for later lines of the same script only.
    let response = run_kg(
        &mut client,
        "use beta; get concept:beta_marker; get concept:alpha_marker",
    );
    assert_step_ok(&response, 0);
    assert_step_ok(&response, 1);
    assert_step_error(&response, 2, "not_found");

    // The next request starts from the instance default again.
    let response = run_kg(&mut client, "get concept:alpha_marker");
    assert_step_ok(&response, 0);
    let response = run_kg(&mut client, "get concept:beta_marker");
    assert_step_error(&response, 0, "not_found");

    // The top-level graph argument outranks the instance default.
    let response = run_kg_with_graph(&mut client, "beta", "get concept:beta_marker");
    assert_step_ok(&response, 0);
    let response = run_kg_with_graph(&mut client, "beta", "get concept:alpha_marker");
    assert_step_error(&response, 0, "not_found");
}

#[test]
fn two_instances_keep_independent_defaults() {
    let (_dir, home) = fixture_with_graphs(&["alpha", "beta"]);
    let mut first = spawn(&home, &home, SpawnOptions::with_graph("alpha"));
    let mut second = spawn(
        &home,
        &home,
        SpawnOptions::with_env("KG_DEFAULT_GRAPH", "beta"),
    );

    let response = run_kg(&mut first, "get concept:alpha_marker");
    assert_step_ok(&response, 0);
    let response = run_kg(&mut second, "get concept:alpha_marker");
    assert_step_error(&response, 0, "not_found");
    let response = run_kg(&mut second, "get concept:beta_marker");
    assert_step_ok(&response, 0);

    // Scoping one instance must not affect the other.
    let response = run_kg(&mut first, "use beta; get concept:beta_marker");
    assert_step_ok(&response, 1);
    let response = run_kg(&mut second, "get concept:beta_marker");
    assert_step_ok(&response, 0);
    let response = run_kg(&mut second, "get concept:alpha_marker");
    assert_step_error(&response, 0, "not_found");
}

#[test]
fn global_list_and_create_ignore_the_instance_default() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);

    // With a valid default.
    let mut client = spawn(&home, &home, SpawnOptions::with_graph("alpha"));
    let response = run_kg(&mut client, "list graphs");
    assert_step_ok(&response, 0);
    assert!(McpClient::tool_text(&response).contains("alpha"));
    let response = run_kg(&mut client, "kg graph create delta_g");
    assert!(
        !McpClient::tool_is_error(&response),
        "global create with default failed: {}",
        McpClient::tool_text(&response)
    );
    assert!(graph_path(&home, "delta_g").exists());
    drop(client);

    // With a default naming a graph that does not exist yet: startup must
    // not check existence, and global create stays possible (it can create
    // the default graph itself).
    let mut missing = spawn(&home, &home, SpawnOptions::with_graph("later_g"));
    let response = run_kg(&mut missing, "list graphs");
    assert_step_ok(&response, 0);
    let response = run_kg(&mut missing, "kg graph create later_g");
    assert!(
        !McpClient::tool_is_error(&response),
        "global create of the missing default failed: {}",
        McpClient::tool_text(&response)
    );
    let response = run_kg(&mut missing, "stats");
    assert_step_ok(&response, 0);
}

#[test]
fn unconfigured_graph_scoped_command_still_requires_graph_without_mutation() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);
    let mut client = plain(&home);
    let before = graph_bytes(&home, "alpha");

    let response = run_kg(&mut client, "find alpha");
    assert!(McpClient::tool_is_error(&response));
    let error = assert_step_error(&response, 0, "graph_required");
    assert_eq!(error["reason"], "graph_required");
    assert_eq!(
        error["recovery"]["action"], "select_graph",
        "graph_required should offer graph selection hints: {error}"
    );

    assert_eq!(graph_bytes(&home, "alpha"), before);
}

#[test]
fn missing_default_graph_is_not_found_without_fallback() {
    let (_dir, home) = fixture_with_graphs(&["alpha", "beta"]);
    let alpha_before = graph_bytes(&home, "alpha");
    let beta_before = graph_bytes(&home, "beta");

    let mut client = spawn(&home, &home, SpawnOptions::with_graph("missing_g"));

    // Read: reports the missing selected graph instead of using alpha/beta.
    let response = run_kg(&mut client, "get concept:alpha_marker");
    let error = assert_step_error(&response, 0, "not_found");
    assert_eq!(error["reason"], "graph_not_found", "{error}");

    // Write: also not_found, with a not-committed outcome, and no other
    // graph (or the missing one) is created/mutated.
    let response = run_kg(&mut client, "add concept:sneaky --name Sneaky");
    assert_step_error(&response, 0, "not_found");
    assert_eq!(
        steps(&response)[0]["commit"]["status"],
        "not_committed",
        "failed write on missing default must not commit anywhere: {}",
        steps(&response)[0]
    );
    assert!(!graph_path(&home, "missing_g").exists());
    assert_eq!(graph_bytes(&home, "alpha"), alpha_before);
    assert_eq!(graph_bytes(&home, "beta"), beta_before);

    // An explicit graph in the same instance still works.
    let response = run_kg_with_graph(&mut client, "alpha", "get concept:alpha_marker");
    assert_step_ok(&response, 0);
}

#[test]
fn default_applies_to_writes_and_leaves_other_graphs_unchanged() {
    let (_dir, home) = fixture_with_graphs(&["alpha", "beta"]);
    let alpha_before = graph_bytes(&home, "alpha");
    let beta_before = graph_bytes(&home, "beta");

    let mut client = spawn(&home, &home, SpawnOptions::with_graph("alpha"));
    let response = run_kg(
        &mut client,
        "add concept:default_write --name \"Default Write\"",
    );
    assert!(
        !McpClient::tool_is_error(&response),
        "graphless write failed: {}",
        McpClient::tool_text(&response)
    );

    assert_ne!(
        graph_bytes(&home, "alpha"),
        alpha_before,
        "graphless write must land in the default graph"
    );
    assert_eq!(
        graph_bytes(&home, "beta"),
        beta_before,
        "graphless write must not touch the non-default graph"
    );

    let response = run_kg(&mut client, "get concept:default_write");
    assert_step_ok(&response, 0);
    let response = run_kg_with_graph(&mut client, "beta", "get concept:default_write");
    assert_step_error(&response, 0, "not_found");
}

#[test]
fn strict_stops_after_missing_default_but_best_effort_recovers() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);
    let mut client = spawn(&home, &home, SpawnOptions::with_graph("missing_g"));

    let response = call(
        &mut client,
        "get concept:alpha_marker; list graphs",
        json!({ "mode": "best_effort" }),
    );
    assert_step_error(&response, 0, "not_found");
    assert_step_ok(&response, 1);

    let response = call(
        &mut client,
        "get concept:alpha_marker; list graphs",
        json!({ "mode": "strict" }),
    );
    assert_step_error(&response, 0, "not_found");
    assert_eq!(
        steps(&response).len(),
        1,
        "strict mode must stop at the failed step: {response}"
    );
}

#[test]
fn blank_request_graph_is_rejected_without_using_default() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);
    let before = graph_bytes(&home, "alpha");
    let mut client = spawn(&home, &home, SpawnOptions::with_graph("alpha"));

    for blank in ["", "   "] {
        let response = client.call_tool(
            "kg",
            json!({ "graph": blank, "script": "get concept:alpha_marker" }),
        );
        let message = format!("{response}");
        assert!(
            response.get("error").is_some() || McpClient::tool_is_error(&response),
            "blank graph {blank:?} must be rejected: {message}"
        );
        assert!(
            message.contains("blank"),
            "rejection should explain the blank graph: {message}"
        );
    }

    assert_eq!(graph_bytes(&home, "alpha"), before);
}

fn run_binary(home: &Path, args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
    let exe = std::env!("CARGO_BIN_EXE_kg-mcp");
    let mut command = Command::new(exe);
    command
        .current_dir(home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("KG_DEFAULT_GRAPH")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run kg-mcp binary")
}

#[test]
fn help_works_without_starting_stdio_server() {
    let (_dir, home) = fixture_with_graphs(&[]);
    let output = run_binary(&home, &["--help"], &[]);
    assert!(output.status.success(), "exit: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--graph"), "{stdout}");
}

#[test]
fn invalid_startup_selection_fails_on_stderr_before_serving() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);

    for (args, envs, needle) in [
        (vec!["--graph", " "], vec![], "blank"),
        (vec!["--graph", "bad name"], vec![], "invalid graph name"),
        (
            vec![],
            vec![("KG_DEFAULT_GRAPH", "bad/name")],
            "KG_DEFAULT_GRAPH",
        ),
        (vec![], vec![("KG_DEFAULT_GRAPH", "  ")], "blank"),
    ] {
        let output = run_binary(&home, &args, &envs);
        assert!(
            !output.status.success(),
            "args {args:?} envs {envs:?} must fail startup"
        );
        assert!(
            output.stdout.is_empty(),
            "startup failure must not pollute stdout: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(needle),
            "stderr should mention {needle}: {stderr}"
        );
    }
}

#[test]
fn malformed_config_fails_startup_only_when_consulted() {
    let (_dir, home) = fixture_with_graphs(&["alpha"]);
    std::fs::write(home.join(".kg.toml"), "default_graph = [\n").expect("write bad config");

    // Consulted (no flag/env): startup error on stderr.
    let output = run_binary(&home, &[], &[]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("config") || stderr.contains("TOML"),
        "stderr should explain the config failure: {stderr}"
    );

    // Not consulted (env supplies the default): the server starts.
    let mut client = spawn(
        &home,
        &home,
        SpawnOptions::with_env("KG_DEFAULT_GRAPH", "alpha"),
    );
    let tools = client.list_tools();
    assert_eq!(
        tools["result"]["tools"].as_array().expect("tools").len(),
        6,
        "env-configured server must start despite the malformed config: {tools}"
    );
}
