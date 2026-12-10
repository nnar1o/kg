//! Unified graph discovery (sprint-014-story-graph-discovery).
//!
//! CLI `kg list`, SCL `list graphs` and the `kg://graphs` MCP resource must
//! advertise the same readable graphs, honoring configured aliases, and every
//! advertised name must resolve through the normal readonly path.

mod common;

use common::mcp::{
    McpClient, create_graph, graph_path, run_kg, run_kg_cli, run_kg_with_graph, setup,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn graph_root(cwd: &Path) -> PathBuf {
    cwd.join(".kg").join("graphs")
}

fn add_bogus_entries(root: &Path) {
    std::fs::create_dir_all(root.join(".git")).expect(".git dir");
    std::fs::write(root.join("README.md"), "# not a graph\n").expect("readme");
    std::fs::write(root.join("random.json"), "{\"hello\":\"world\"}\n").expect("random json");
    std::fs::write(root.join("corrupt.kg"), [0xff, 0xfe, 0x00, 0x01]).expect("corrupt kg");
    std::fs::create_dir_all(root.join("fake_dir.kg")).expect("directory with graph suffix");
}

fn snapshot_bytes(paths: &[PathBuf]) -> Vec<(PathBuf, Vec<u8>)> {
    paths
        .iter()
        .map(|path| {
            (
                path.clone(),
                std::fs::read(path).expect("snapshot graph bytes"),
            )
        })
        .collect()
}

fn assert_bytes_unchanged(before: &[(PathBuf, Vec<u8>)]) {
    for (path, bytes) in before {
        assert_eq!(
            &std::fs::read(path).expect("reread graph bytes"),
            bytes,
            "graph bytes changed for {}",
            path.display()
        );
    }
}

fn resource_graph_paths(client: &mut McpClient) -> Vec<String> {
    let response = client.send_request("resources/read", Some(json!({ "uri": "kg://graphs" })));
    let text = response["result"]["contents"][0]["text"]
        .as_str()
        .expect("resource text");
    let parsed: Value = serde_json::from_str(text).expect("resource JSON array");
    parsed
        .as_array()
        .expect("resource array")
        .iter()
        .map(|entry| entry.as_str().expect("path string").to_owned())
        .collect()
}

fn canonical(path: &Path) -> String {
    std::fs::canonicalize(path)
        .expect("canonicalize")
        .display()
        .to_string()
}

#[test]
fn listings_agree_and_advertise_only_readable_graphs() {
    let (dir, mut client) = setup();
    create_graph(&mut client, "alpha");
    create_graph(&mut client, "beta");
    let root = graph_root(dir.path());
    add_bogus_entries(&root);
    let alpha = graph_path(dir.path(), "alpha");
    let beta = graph_path(dir.path(), "beta");
    let before = snapshot_bytes(&[alpha.clone(), beta.clone()]);

    // SCL listing (script tool).
    let response = run_kg(&mut client, "list graphs");
    assert!(
        !McpClient::tool_is_error(&response),
        "list graphs failed: {}",
        McpClient::tool_text(&response)
    );
    let text = McpClient::tool_text(&response);
    for name in ["alpha", "beta"] {
        assert!(text.contains(name), "SCL list missing {name}: {text}");
    }
    for bogus in [".git", "README", "random", "corrupt", "fake_dir"] {
        assert!(
            !text.contains(bogus),
            "SCL list advertised bogus entry {bogus}: {text}"
        );
    }

    // Advertised names resolve for real reads.
    for name in ["alpha", "beta"] {
        let response = run_kg_with_graph(&mut client, name, "stats");
        assert!(
            !McpClient::tool_is_error(&response),
            "advertised graph {name} does not resolve: {}",
            McpClient::tool_text(&response)
        );
    }

    // CLI global list agrees.
    let cli = run_kg_cli(dir.path(), &["list"]);
    assert!(cli.contains("= graphs (2)"), "CLI list: {cli}");
    for name in ["alpha", "beta"] {
        assert!(
            cli.contains(&format!("- {name}")),
            "CLI list missing {name}: {cli}"
        );
    }
    // Bogus entries may be named in bounded skip diagnostics, but must
    // never appear as advertised graph lines.
    let advertised: Vec<&str> = cli
        .lines()
        .filter_map(|line| line.strip_prefix("- "))
        .collect();
    assert_eq!(advertised, vec!["alpha", "beta"], "CLI list: {cli}");
    for bogus in [".git", "README", "random", "corrupt", "fake_dir"] {
        assert!(
            !advertised.contains(&bogus),
            "CLI list advertised bogus entry {bogus}: {cli}"
        );
    }
    assert!(
        cli.contains("warning [invalid_graph_candidate]"),
        "CLI list should carry bounded skip diagnostics: {cli}"
    );

    // MCP resource carries the selected paths of the same inventory.
    let paths = resource_graph_paths(&mut client);
    let mut sorted = paths.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted,
        vec![canonical(&alpha), canonical(&beta)],
        "resource paths must be the advertised selected paths"
    );

    assert_bytes_unchanged(&before);
}

#[test]
fn configured_alias_is_advertised_everywhere_and_resolves() {
    let (dir, mut client) = setup();
    create_graph(&mut client, "realgraph");
    let config_path = dir.path().join(".kg.toml");
    let mut raw = std::fs::read_to_string(&config_path).unwrap_or_default();
    if !raw.ends_with('\n') && !raw.is_empty() {
        raw.push('\n');
    }
    raw.push_str("[graphs]\nalias_name = \".kg/graphs/realgraph.kg\"\n");
    std::fs::write(&config_path, raw).expect("write alias config");
    let real = graph_path(dir.path(), "realgraph");
    let before = snapshot_bytes(std::slice::from_ref(&real));

    let text = McpClient::tool_text(&run_kg(&mut client, "list graphs"));
    assert!(
        text.contains("alias_name"),
        "SCL list missing configured alias: {text}"
    );
    assert!(
        text.contains("realgraph"),
        "SCL list missing real graph: {text}"
    );

    let response = run_kg_with_graph(&mut client, "alias_name", "stats");
    assert!(
        !McpClient::tool_is_error(&response),
        "alias does not resolve for reads: {}",
        McpClient::tool_text(&response)
    );

    let cli = run_kg_cli(dir.path(), &["list"]);
    assert!(
        cli.contains("- alias_name"),
        "CLI list missing configured alias: {cli}"
    );

    let paths = resource_graph_paths(&mut client);
    assert!(
        paths.contains(&canonical(&real)),
        "resource must contain the alias target path: {paths:?}"
    );

    assert_bytes_unchanged(&before);
}

#[test]
fn explicit_missing_graph_never_falls_back_to_a_discovered_graph() {
    let (dir, mut client) = setup();
    create_graph(&mut client, "only_graph");
    let only = graph_path(dir.path(), "only_graph");
    let before = snapshot_bytes(&[only]);

    let response = run_kg_with_graph(&mut client, "missing_graph_xyz", "find fridge");
    assert!(
        McpClient::tool_is_error(&response),
        "missing graph must fail"
    );
    let step = McpClient::structured_content(&response).expect("structured")["steps"][0].clone();
    assert_eq!(step["error"]["code"], "not_found", "{step}");
    assert_eq!(step["error"]["reason"], "graph_not_found", "{step}");
    let hints = step["error"]["recovery"]["graphs"]
        .as_array()
        .expect("graph hints");
    assert!(
        hints.iter().any(|name| name == "only_graph"),
        "hints must offer the real graph without selecting it: {step}"
    );
    assert_eq!(step["error"]["recovery"]["available_total"], 1, "{step}");
    assert_eq!(step["error"]["recovery"]["omitted"], 0, "{step}");

    assert_bytes_unchanged(&before);
}

fn first_error_step(response: &Value) -> Value {
    McpClient::structured_content(response).expect("structured")["steps"][0]["error"].clone()
}

#[test]
fn graph_required_hints_are_bounded_to_five_complete_names() {
    let (dir, mut client) = setup();
    let mut paths = Vec::new();
    for index in 0..7 {
        let name = format!("hint_graph_{index}");
        create_graph(&mut client, &name);
        paths.push(graph_path(dir.path(), &name));
    }
    // One long multibyte name: the names array must stay within 256 UTF-8
    // bytes by dropping whole names, never by truncating one.
    let long_name = "gr\u{00fc}\u{00df}te_graph_mit_einem_sehr_langen_namen_fuer_das_budget";
    create_graph(&mut client, long_name);
    paths.push(graph_path(dir.path(), long_name));
    let before = snapshot_bytes(&paths);

    // Missing scope (no graph argument) -> graph_required with bounded hints.
    let response = run_kg(&mut client, "find fridge");
    assert!(
        McpClient::tool_is_error(&response),
        "unscoped find must fail"
    );
    let error = first_error_step(&response);
    assert_eq!(error["code"], "graph_required", "{error}");
    let recovery = &error["recovery"];
    let hints = recovery["graphs"].as_array().expect("graph hints");
    assert_eq!(hints.len(), 5, "at most five hints: {error}");
    assert!(hints.len() <= 5);
    let serialized_names = serde_json::to_string(hints).expect("serialize hints");
    assert!(
        serialized_names.len() <= 256,
        "names array exceeds 256 UTF-8 bytes: {} bytes",
        serialized_names.len()
    );
    let known: Vec<String> = (0..7)
        .map(|index| format!("hint_graph_{index}"))
        .chain([long_name.to_owned()])
        .collect();
    for hint in hints {
        let name = hint.as_str().expect("hint name");
        assert!(
            known.iter().any(|candidate| candidate == name),
            "hint {name} is not a complete graph name"
        );
    }
    let hint_names: Vec<&str> = hints.iter().filter_map(Value::as_str).collect();
    let mut sorted = hint_names.clone();
    sorted.sort();
    assert_eq!(hint_names, sorted, "hints must be sorted: {error}");
    assert_eq!(recovery["available_total"], 8, "{error}");
    assert_eq!(recovery["omitted"], 3, "{error}");
    assert!(recovery["discovery_unavailable"].is_null(), "{error}");

    // Every hinted name really resolves; hints never select a scope.
    for hint in hints {
        let name = hint.as_str().expect("hint name");
        let response = run_kg_with_graph(&mut client, name, "stats");
        assert!(
            !McpClient::tool_is_error(&response),
            "hinted graph {name} does not resolve: {}",
            McpClient::tool_text(&response)
        );
    }
    let response = run_kg(&mut client, "find fridge");
    assert!(
        McpClient::tool_is_error(&response),
        "hints must not auto-select a graph"
    );

    assert_bytes_unchanged(&before);
}

#[test]
fn graph_required_with_empty_and_unavailable_inventory() {
    // Empty inventory: no graphs exist yet.
    let (_dir, mut client) = setup();
    let response = run_kg(&mut client, "find fridge");
    assert!(McpClient::tool_is_error(&response));
    let error = first_error_step(&response);
    assert_eq!(error["code"], "graph_required", "{error}");
    assert_eq!(error["recovery"]["available_total"], 0, "{error}");
    assert_eq!(error["recovery"]["omitted"], 0, "{error}");
    assert!(
        error["recovery"]["graphs"].is_null()
            || error["recovery"]["graphs"]
                .as_array()
                .is_some_and(Vec::is_empty),
        "empty inventory must not invent hints: {error}"
    );

    // Unavailable inventory: a configured graph directory is a plain file,
    // so discovery fails without inventing names or changing the error code.
    let (dir, mut client) = setup();
    create_graph(&mut client, "real_graph");
    let blocker = dir.path().join("not_a_dir");
    std::fs::write(&blocker, "plain file\n").expect("blocker file");
    let config_path = dir.path().join(".kg.toml");
    let mut raw = std::fs::read_to_string(&config_path).unwrap_or_default();
    if !raw.ends_with('\n') && !raw.is_empty() {
        raw.push('\n');
    }
    raw.push_str("graph_dirs = [\"not_a_dir\"]\n");
    std::fs::write(&config_path, raw).expect("write config");
    let real = graph_path(dir.path(), "real_graph");
    let before = snapshot_bytes(&[real]);

    let response = run_kg(&mut client, "find fridge");
    assert!(McpClient::tool_is_error(&response));
    let error = first_error_step(&response);
    assert_eq!(error["code"], "graph_required", "{error}");
    assert_eq!(error["recovery"]["discovery_unavailable"], true, "{error}");
    assert!(error["recovery"]["available_total"].is_null(), "{error}");
    assert!(
        error["recovery"]["graphs"].is_null()
            || error["recovery"]["graphs"]
                .as_array()
                .is_some_and(Vec::is_empty),
        "unavailable discovery must not invent hints: {error}"
    );

    assert_bytes_unchanged(&before);
}
