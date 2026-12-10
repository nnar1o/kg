//! Typed MCP read tools (`kg_find` / `kg_get`) stdio contract tests.
//!
//! Covers sprint-014-story-typed-read-tools: exact tool inventory and
//! schemas, graph resolution (explicit, env default, config default,
//! missing), argument validation, literal-query safety, paging, CLI
//! parity for ranked and explicit match modes, detail levels, read-only
//! graph byte preservation, and short-SCL multiword find ergonomics.

mod common;

use std::path::Path;

use common::mcp::{McpClient, graph_path, run_kg_cli};
use serde_json::{Value, json};
use tempfile::TempDir;

const GRAPH: &str = "fridge";

fn node_type_for(id: &str) -> &'static str {
    match id.split(':').next().unwrap_or_default() {
        "feature" => "Feature",
        _ => "Concept",
    }
}

fn add_node(
    cwd: &Path,
    id: &str,
    name: &str,
    description: &str,
    facts: &[&str],
    alias: Option<&str>,
) {
    let mut args: Vec<&str> = vec![
        "graph",
        GRAPH,
        "node",
        "add",
        id,
        "--type",
        node_type_for(id),
        "--name",
        name,
        "--description",
        description,
    ];
    for fact in facts {
        args.push("--fact");
        args.push(fact);
    }
    if let Some(alias) = alias {
        args.push("--alias");
        args.push(alias);
    }
    run_kg_cli(cwd, &args);
}

/// Build the shared fixture graph through the CLI, then spawn a client with
/// the given extra environment (KG_DEFAULT_GRAPH neutralized by default).
fn setup_fridge(envs: &[(&str, &str)]) -> (TempDir, McpClient) {
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path().to_path_buf();
    run_kg_cli(&cwd, &["create", GRAPH]);
    add_node(
        &cwd,
        "concept:smart_fridge",
        "Smart Fridge",
        "A fridge with wifi diagnostics for kernel 7.2 regression checks",
        &["Runs kernel 7.2", "Second fact", "Third fact"],
        Some("icebox"),
    );
    add_node(
        &cwd,
        "concept:plain_fridge",
        "Plain Fridge",
        "Basic cooling box",
        &[],
        None,
    );
    add_node(
        &cwd,
        "feature:fridge_debug",
        "Fridge Debug",
        "Hidden fridge debug feature",
        &[],
        None,
    );
    add_node(
        &cwd,
        "concept:zaba_cafe",
        "Zaba Cafe",
        "cafe zaba pond notes",
        &[],
        None,
    );
    run_kg_cli(
        &cwd,
        &[
            "graph",
            GRAPH,
            "note",
            "add",
            "concept:smart_fridge",
            "--text",
            "Check seal quarterly",
            "--tag",
            "maintenance",
        ],
    );
    run_kg_cli(
        &cwd,
        &[
            "graph",
            GRAPH,
            "edge",
            "add",
            "concept:smart_fridge",
            "HAS",
            "concept:plain_fridge",
        ],
    );

    // The harness removes any inherited KG_DEFAULT_GRAPH before applying
    // `envs`; a blank value would now be a startup error, not "unset".
    let all_envs: Vec<(&str, &str)> = envs.to_vec();
    let client = McpClient::spawn_with_env(&cwd, common::mcp::DEFAULT_REQUEST_TIMEOUT, &all_envs);
    (dir, client)
}

fn structured(response: &Value) -> &Value {
    McpClient::structured_content(response).expect("structuredContent")
}

fn graph_bytes(cwd: &Path) -> Vec<u8> {
    std::fs::read(graph_path(cwd, GRAPH)).expect("graph file bytes")
}

/// A typed tool error: isError true, structured status/error code, and text
/// that is the same error DTO serialized.
fn assert_typed_error(response: &Value, code: &str) -> Value {
    assert!(
        McpClient::tool_is_error(response),
        "expected tool error: {response}"
    );
    let body = structured(response).clone();
    assert_eq!(body["status"], "error", "{body}");
    assert_eq!(body["error"]["code"], code, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|m| !m.is_empty()),
        "{body}"
    );
    let text: Value = serde_json::from_str(&McpClient::tool_text(response))
        .expect("error text must be the serialized error DTO");
    assert_eq!(
        text, body,
        "text and structuredContent must represent the same result"
    );
    body
}

fn hit_ids_scores(body: &Value) -> Vec<(String, i64)> {
    body["hits"]
        .as_array()
        .expect("hits array")
        .iter()
        .map(|hit| {
            (
                hit["id"].as_str().expect("hit id").to_owned(),
                hit["score"].as_i64().expect("hit score"),
            )
        })
        .collect()
}

#[test]
fn tools_list_exposes_typed_reads_with_exact_schemas() {
    let (_dir, mut client) = setup_fridge(&[]);

    let response = client.list_tools();
    let tools = response["result"]["tools"].as_array().expect("tools array");
    let mut names: Vec<&str> = tools
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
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
            "kg_schema",
        ],
        "sprint-014 integrated inventory is exactly six tools"
    );

    let find_tool = tools
        .iter()
        .find(|t| t["name"] == "kg_find")
        .expect("kg_find");
    let find_schema = &find_tool["inputSchema"];
    let required: Vec<&str> = find_schema["required"]
        .as_array()
        .expect("kg_find required")
        .iter()
        .map(|v| v.as_str().expect("required name"))
        .collect();
    assert_eq!(required, vec!["query"]);
    let props = find_schema["properties"]
        .as_object()
        .expect("kg_find properties");
    for expected in [
        "query",
        "graph",
        "limit",
        "offset",
        "match",
        "include_features",
        "detail",
    ] {
        assert!(
            props.contains_key(expected),
            "kg_find schema missing {expected}"
        );
    }
    assert!(
        !props.contains_key("budget_bytes"),
        "budget_bytes is sprint 015, not sprint 014"
    );
    let find_desc = find_tool["description"]
        .as_str()
        .expect("kg_find description");
    assert!(
        find_desc.contains("default"),
        "description must explain graph default: {find_desc}"
    );

    let get_tool = tools
        .iter()
        .find(|t| t["name"] == "kg_get")
        .expect("kg_get");
    let get_schema = &get_tool["inputSchema"];
    let required: Vec<&str> = get_schema["required"]
        .as_array()
        .expect("kg_get required")
        .iter()
        .map(|v| v.as_str().expect("required name"))
        .collect();
    assert_eq!(required, vec!["id"]);
    let props = get_schema["properties"]
        .as_object()
        .expect("kg_get properties");
    for expected in ["id", "graph", "detail"] {
        assert!(
            props.contains_key(expected),
            "kg_get schema missing {expected}"
        );
    }
    assert!(!props.contains_key("budget_bytes"));
}

#[test]
fn find_and_get_one_call_without_graph_selection() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let before = graph_bytes(dir.path());

    let found = client.call_tool("kg_find", json!({ "query": "fridge" }));
    assert!(!McpClient::tool_is_error(&found), "{found}");
    let body = structured(&found).clone();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["graph"], GRAPH);
    let hits = body["hits"].as_array().expect("hits");
    assert!(
        hits.iter().any(|h| h["id"] == "concept:smart_fridge"),
        "{body}"
    );
    assert!(
        hits.iter().any(|h| h["id"] == "concept:plain_fridge"),
        "{body}"
    );
    assert!(
        !hits.iter().any(|h| h["id"] == "feature:fridge_debug"),
        "Feature nodes are excluded by default: {body}"
    );
    let first = hits[0].clone();
    assert_eq!(first["type"], "Concept");
    assert!(first["name"].as_str().is_some_and(|n| !n.is_empty()));
    assert!(first["description"].as_str().is_some_and(|d| !d.is_empty()));
    assert!(first["score"].as_i64().is_some());
    assert_eq!(first["origin"], "lexical");

    let got = client.call_tool("kg_get", json!({ "id": first["id"] }));
    assert!(!McpClient::tool_is_error(&got), "{got}");
    let body = structured(&got).clone();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["graph"], GRAPH);
    assert_eq!(body["node"]["id"], first["id"]);
    assert_eq!(body["node"]["name"], first["name"]);
    assert_eq!(body["truncated"], false);

    assert_eq!(
        graph_bytes(dir.path()),
        before,
        "typed reads must not change graph bytes"
    );
}

#[test]
fn config_file_default_graph_and_explicit_override() {
    let (dir, client) = setup_fridge(&[]);
    // A second graph proves explicit selection beats the configured default.
    run_kg_cli(dir.path(), &["create", "other"]);
    let mut other_args: Vec<&str> = vec![
        "graph",
        "other",
        "node",
        "add",
        "concept:other_fridge",
        "--type",
        "Concept",
        "--name",
        "Other Fridge",
        "--description",
        "fridge in other graph",
    ];
    other_args.push("--fact");
    other_args.push("other fact");
    run_kg_cli(dir.path(), &other_args);
    std::fs::write(
        dir.path().join(".kg.toml"),
        format!("default_graph = \"{GRAPH}\"\n"),
    )
    .expect("write .kg.toml");

    // The client above was spawned before the config existed in its cwd;
    // typed reads resolve the configured default per call, so respawn to
    // mirror an instance started in the configured workspace.
    drop(client);
    let client = McpClient::spawn_with_env(dir.path(), common::mcp::DEFAULT_REQUEST_TIMEOUT, &[]);
    let mut client = client;

    let defaulted = client.call_tool("kg_find", json!({ "query": "fridge" }));
    assert!(!McpClient::tool_is_error(&defaulted), "{defaulted}");
    assert_eq!(structured(&defaulted)["graph"], GRAPH);

    let explicit = client.call_tool("kg_find", json!({ "query": "fridge", "graph": "other" }));
    assert!(!McpClient::tool_is_error(&explicit), "{explicit}");
    let body = structured(&explicit).clone();
    assert_eq!(body["graph"], "other");
    assert_eq!(body["hits"][0]["id"], "concept:other_fridge");
}

#[test]
fn missing_graphs_are_coded_errors() {
    let (dir, mut client) = setup_fridge(&[]);
    let before = graph_bytes(dir.path());

    let no_graph = client.call_tool("kg_find", json!({ "query": "fridge" }));
    let body = assert_typed_error(&no_graph, "graph_required");
    assert!(
        body["error"]["message"]
            .as_str()
            .expect("message")
            .contains("graph"),
        "{body}"
    );

    let no_graph_get = client.call_tool("kg_get", json!({ "id": "concept:smart_fridge" }));
    assert_typed_error(&no_graph_get, "graph_required");

    let missing = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "graph": "no_such_graph" }),
    );
    assert_typed_error(&missing, "not_found");

    assert_eq!(graph_bytes(dir.path()), before);
}

#[test]
fn invalid_arguments_are_typed_errors() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let before = graph_bytes(dir.path());

    let long_query = "x".repeat(513);
    let find_cases: Vec<Value> = vec![
        json!({ "query": "" }),
        json!({ "query": "   " }),
        json!({ "query": long_query }),
        json!({ "query": "fridge", "limit": 0 }),
        json!({ "query": "fridge", "limit": 21 }),
        json!({ "query": "fridge", "limit": -1 }),
        json!({ "query": "fridge", "offset": -1 }),
        json!({ "query": "fridge", "match": "bogus" }),
        json!({ "query": "fridge", "detail": "bogus" }),
        json!({ "query": "fridge", "graph": "   " }),
    ];
    for args in find_cases {
        let response = client.call_tool("kg_find", args.clone());
        assert_typed_error(&response, "invalid_argument");
    }

    for args in [
        json!({ "id": "" }),
        json!({ "id": "   " }),
        json!({ "id": "concept:smart_fridge", "detail": "everything" }),
        json!({ "id": "concept:smart_fridge", "graph": " " }),
    ] {
        let response = client.call_tool("kg_get", args.clone());
        assert_typed_error(&response, "invalid_argument");
    }

    assert_eq!(
        graph_bytes(dir.path()),
        before,
        "invalid calls must not mutate"
    );
}

#[test]
fn wrong_types_and_unknown_fields_are_rejected() {
    let (_dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);

    // Decoding failures surface as JSON-RPC invalid params; either an RPC
    // error or a typed tool error is acceptable, success is not.
    let cases = [
        ("kg_find", json!({ "query": 42 })),
        ("kg_find", json!({ "query": "fridge", "limit": "5" })),
        (
            "kg_find",
            json!({ "query": "fridge", "include_features": "yes" }),
        ),
        ("kg_find", json!({ "query": "fridge", "bogus": 1 })),
        ("kg_find", json!({ "query": "fridge", "budget_bytes": 100 })),
        ("kg_get", json!({ "id": 7 })),
        (
            "kg_get",
            json!({ "id": "concept:smart_fridge", "extra": true }),
        ),
    ];
    for (tool, args) in cases {
        let response = client.call_tool(tool, args.clone());
        let rejected = response.get("error").is_some() || McpClient::tool_is_error(&response);
        assert!(rejected, "{tool} {args} must be rejected: {response}");
    }

    let ok = client.call_tool("kg_get", json!({ "id": "concept:smart_fridge" }));
    assert!(
        !McpClient::tool_is_error(&ok),
        "graph must survive rejected calls: {ok}"
    );
}

#[test]
fn literal_query_is_never_executed() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let before = graph_bytes(dir.path());

    for query in [
        "fridge\"; remove concept:smart_fridge; \"",
        "x; use other; stats",
        "line1\nremove concept:plain_fridge",
        "$(remove concept:smart_fridge)",
        "fridge --limit 999",
    ] {
        let response = client.call_tool("kg_find", json!({ "query": query }));
        assert!(
            !McpClient::tool_is_error(&response),
            "query {query:?} must be literal search: {response}"
        );
    }

    assert_eq!(graph_bytes(dir.path()), before);
    let got = client.call_tool("kg_get", json!({ "id": "concept:smart_fridge" }));
    assert!(
        !McpClient::tool_is_error(&got),
        "injection query must not remove nodes: {got}"
    );
}

#[test]
fn no_match_is_success_and_missing_id_is_not_found() {
    let (_dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);

    let none = client.call_tool("kg_find", json!({ "query": "zzzznomatchhere" }));
    assert!(!McpClient::tool_is_error(&none), "{none}");
    let body = structured(&none).clone();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["hits"], json!([]));
    assert_eq!(body["matched_total"], 0);
    assert_eq!(body["total"], 0);
    assert_eq!(body["returned"], 0);
    assert_eq!(body["truncated"], false);
    assert!(body.get("next_offset").is_none(), "no next page: {body}");

    let missing = client.call_tool("kg_get", json!({ "id": "concept:does_not_exist" }));
    let body = assert_typed_error(&missing, "not_found");
    assert_eq!(body["graph"], GRAPH);
    assert_eq!(body["error"]["reason"], "node_not_found");
}

#[test]
fn paging_walks_all_hits_deterministically() {
    let (_dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);

    let all = client.call_tool("kg_find", json!({ "query": "fridge", "limit": 20 }));
    let all_body = structured(&all).clone();
    let expected = hit_ids_scores(&all_body);
    assert!(expected.len() >= 2, "{all_body}");
    assert_eq!(all_body["truncated"], false);
    assert!(all_body.get("next_offset").is_none());

    let mut walked: Vec<(String, i64)> = Vec::new();
    let mut offset = 0usize;
    loop {
        let page = client.call_tool(
            "kg_find",
            json!({ "query": "fridge", "limit": 1, "offset": offset }),
        );
        assert!(!McpClient::tool_is_error(&page), "{page}");
        let body = structured(&page).clone();
        assert_eq!(body["offset"], offset);
        assert_eq!(body["matched_total"], all_body["matched_total"]);
        walked.extend(hit_ids_scores(&body));
        match body.get("next_offset").and_then(Value::as_u64) {
            Some(next) => {
                assert_eq!(body["truncated"], true);
                offset = next as usize;
            }
            None => break,
        }
    }
    assert_eq!(
        walked, expected,
        "pages must concatenate to the unpaged order"
    );

    let beyond = client.call_tool("kg_find", json!({ "query": "fridge", "offset": 999 }));
    let body = structured(&beyond).clone();
    assert_eq!(body["hits"], json!([]));
    assert_eq!(body["returned"], 0);
    assert_eq!(body["truncated"], false);
    assert!(body.get("next_offset").is_none());
}

#[test]
fn cli_parity_ranked_ordered_ids_and_scores() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let cwd = dir.path();

    // CLI legacy ranked JSON (features included by the legacy path).
    let cli_out = run_kg_cli(
        cwd,
        &[
            "graph", GRAPH, "node", "find", "fridge", "--limit", "20", "--json",
        ],
    );
    let cli_json: Value = serde_json::from_str(&cli_out).expect("CLI ranked json");
    let cli_ranked: Vec<(String, i64)> = cli_json["queries"][0]["nodes"]
        .as_array()
        .expect("cli nodes")
        .iter()
        .map(|n| {
            (
                n["node"]["id"].as_str().expect("cli id").to_owned(),
                n["score"].as_i64().expect("cli score"),
            )
        })
        .collect();
    assert!(
        cli_ranked
            .iter()
            .any(|(id, _)| id == "feature:fridge_debug"),
        "CLI legacy includes features: {cli_ranked:?}"
    );

    let typed = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "limit": 20, "include_features": true }),
    );
    assert!(!McpClient::tool_is_error(&typed), "{typed}");
    assert_eq!(hit_ids_scores(structured(&typed)), cli_ranked);

    // Typed default (features excluded) == CLI --exclude-features.
    let cli_excl_out = run_kg_cli(
        cwd,
        &[
            "graph",
            GRAPH,
            "node",
            "find",
            "fridge",
            "--limit",
            "20",
            "--json",
            "--exclude-features",
        ],
    );
    let cli_excl: Value = serde_json::from_str(&cli_excl_out).expect("CLI exclude-features json");
    let cli_excl_ranked: Vec<(String, i64)> = cli_excl["pages"][0]["hits"]
        .as_array()
        .expect("cli hits")
        .iter()
        .map(|h| {
            (
                h["id"].as_str().expect("cli hit id").to_owned(),
                h["score"].as_i64().expect("cli hit score"),
            )
        })
        .collect();
    let typed_default = client.call_tool("kg_find", json!({ "query": "fridge", "limit": 20 }));
    assert_eq!(hit_ids_scores(structured(&typed_default)), cli_excl_ranked);
}

#[test]
fn cli_parity_explicit_match_modes_and_features_flag() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let cwd = dir.path();

    let cases: Vec<(&str, &str)> = vec![
        ("any", "wifi"),
        ("all", "fridge"),
        ("phrase", "smart fridge"),
        ("exact-id", "concept:smart_fridge"),
    ];
    for (mode, query) in cases {
        let cli_out = run_kg_cli(
            cwd,
            &[
                "graph",
                GRAPH,
                "node",
                "find",
                query,
                "--match",
                mode,
                "--limit",
                "20",
                "--json",
                "--exclude-features",
            ],
        );
        let cli_json: Value = serde_json::from_str(&cli_out).expect("CLI match json");
        let cli_hits: Vec<(String, i64)> = cli_json["pages"][0]["hits"]
            .as_array()
            .expect("cli pages hits")
            .iter()
            .map(|h| {
                (
                    h["id"].as_str().expect("id").to_owned(),
                    h["score"].as_i64().expect("score"),
                )
            })
            .collect();

        let typed = client.call_tool(
            "kg_find",
            json!({ "query": query, "match": mode, "limit": 20, "include_features": false }),
        );
        assert!(!McpClient::tool_is_error(&typed), "{mode}: {typed}");
        assert_eq!(hit_ids_scores(structured(&typed)), cli_hits, "mode {mode}");

        // include_features=true must match the CLI default for the same mode.
        let cli_feat_out = run_kg_cli(
            cwd,
            &[
                "graph", GRAPH, "node", "find", query, "--match", mode, "--limit", "20", "--json",
            ],
        );
        let cli_feat: Value = serde_json::from_str(&cli_feat_out).expect("CLI match json");
        let feat_hits: Vec<String> = cli_feat["pages"][0]["hits"]
            .as_array()
            .expect("hits")
            .iter()
            .map(|h| h["id"].as_str().expect("id").to_owned())
            .collect();
        let typed_feat = client.call_tool(
            "kg_find",
            json!({ "query": query, "match": mode, "limit": 20, "include_features": true }),
        );
        let typed_ids: Vec<String> = hit_ids_scores(structured(&typed_feat))
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(typed_ids, feat_hits, "mode {mode} include_features");
    }
}

#[test]
fn get_detail_levels_compact_and_full() {
    let (_dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);

    let compact = client.call_tool("kg_get", json!({ "id": "concept:smart_fridge" }));
    assert!(!McpClient::tool_is_error(&compact), "{compact}");
    let body = structured(&compact).clone();
    let node = &body["node"];
    assert_eq!(node["id"], "concept:smart_fridge");
    assert_eq!(node["type"], "Concept");
    assert!(
        node["description"]
            .as_str()
            .is_some_and(|d| d.contains("wifi")),
        "{node}"
    );
    assert_eq!(
        node["facts"].as_array().expect("compact facts").len(),
        2,
        "compact caps stored facts at 2: {node}"
    );
    assert_eq!(
        body["truncated"], true,
        "third fact omitted in compact: {body}"
    );
    for full_only in ["aliases", "sources", "notes", "relations"] {
        assert!(
            node.get(full_only).is_none(),
            "compact must omit {full_only}: {node}"
        );
    }

    let full = client.call_tool(
        "kg_get",
        json!({ "id": "concept:smart_fridge", "detail": "full" }),
    );
    assert!(!McpClient::tool_is_error(&full), "{full}");
    let body = structured(&full).clone();
    let node = &body["node"];
    assert_eq!(body["truncated"], false);
    assert_eq!(node["facts"].as_array().expect("full facts").len(), 3);
    assert!(
        node["aliases"]
            .as_array()
            .expect("aliases")
            .iter()
            .any(|a| a == "icebox"),
        "{node}"
    );
    assert!(
        !node["sources"].as_array().expect("sources").is_empty(),
        "{node}"
    );
    let notes = node["notes"].as_array().expect("full notes");
    assert!(
        notes
            .iter()
            .any(|n| n["body"].as_str().is_some_and(|b| b.contains("Check seal"))),
        "{node}"
    );
    let relations = node["relations"].as_array().expect("full relations");
    assert!(
        relations
            .iter()
            .any(|r| r["relation"] == "HAS" && r["target_id"] == "concept:plain_fridge"),
        "{node}"
    );
    assert!(
        node.get("importance").is_some(),
        "full adds node metadata: {node}"
    );
}

#[test]
fn repeated_reads_are_stable() {
    let (_dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);

    let first = client.call_tool("kg_find", json!({ "query": "fridge wifi" }));
    let second = client.call_tool("kg_find", json!({ "query": "fridge wifi" }));
    assert!(!McpClient::tool_is_error(&first));
    assert_eq!(structured(&first), structured(&second));
    assert_eq!(McpClient::tool_text(&first), McpClient::tool_text(&second));

    let get_first = client.call_tool(
        "kg_get",
        json!({ "id": "concept:smart_fridge", "detail": "full" }),
    );
    let get_second = client.call_tool(
        "kg_get",
        json!({ "id": "concept:smart_fridge", "detail": "full" }),
    );
    assert_eq!(structured(&get_first), structured(&get_second));
    assert_eq!(
        McpClient::tool_text(&get_first),
        McpClient::tool_text(&get_second)
    );
}

fn scl_hit_ids(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.strip_prefix("# "))
        .map(|rest| rest.split('|').next().expect("id").trim().to_owned())
        .collect()
}

#[test]
fn scl_unquoted_multiword_matches_quoted_and_flags_parse() {
    let (_dir, mut client) = setup_fridge(&[]);

    let unquoted =
        common::mcp::run_kg_with_graph(&mut client, GRAPH, "find kernel 7.2 regression --limit 5");
    assert!(
        !McpClient::tool_is_error(&unquoted),
        "{}",
        McpClient::tool_text(&unquoted)
    );
    let quoted = common::mcp::run_kg_with_graph(
        &mut client,
        GRAPH,
        "find \"kernel 7.2 regression\" --limit 5",
    );
    assert!(
        !McpClient::tool_is_error(&quoted),
        "{}",
        McpClient::tool_text(&quoted)
    );
    assert_eq!(
        scl_hit_ids(&McpClient::tool_text(&unquoted)),
        scl_hit_ids(&McpClient::tool_text(&quoted)),
        "unquoted multiword must equal the quoted single query"
    );
    assert!(
        scl_hit_ids(&McpClient::tool_text(&unquoted)).contains(&"concept:smart_fridge".to_owned())
    );

    let searched = common::mcp::run_kg_with_graph(
        &mut client,
        GRAPH,
        "search kernel 7.2 regression --limit 5",
    );
    assert!(
        !McpClient::tool_is_error(&searched),
        "{}",
        McpClient::tool_text(&searched)
    );
    assert_eq!(
        scl_hit_ids(&McpClient::tool_text(&searched)),
        scl_hit_ids(&McpClient::tool_text(&unquoted))
    );
}

#[test]
fn scl_flag_errors_are_actionable_and_quoted_hyphen_survives() {
    let (_dir, mut client) = setup_fridge(&[]);

    let unknown = common::mcp::run_kg_with_graph(&mut client, GRAPH, "find kernel --bogus 1");
    assert!(McpClient::tool_is_error(&unknown), "{unknown}");
    let text = McpClient::tool_text(&unknown);
    assert!(text.contains("--bogus"), "error must name the flag: {text}");
    assert!(
        text.contains("find"),
        "error must carry a valid example: {text}"
    );

    let missing_value = common::mcp::run_kg_with_graph(&mut client, GRAPH, "find kernel --limit");
    assert!(McpClient::tool_is_error(&missing_value), "{missing_value}");
    assert!(McpClient::tool_text(&missing_value).contains("--limit"));

    let flag_first = common::mcp::run_kg_with_graph(&mut client, GRAPH, "find --limit 5");
    assert!(
        McpClient::tool_is_error(&flag_first),
        "flag-first find has no query: {flag_first}"
    );

    let quoted_hyphen = common::mcp::run_kg_with_graph(
        &mut client,
        GRAPH,
        "find \"--kernel regression\" --limit 5",
    );
    assert!(
        !McpClient::tool_is_error(&quoted_hyphen),
        "quoted leading-hyphen query is literal text: {}",
        McpClient::tool_text(&quoted_hyphen)
    );
}

#[test]
fn scl_unicode_multiword_and_canonical_multi_query_unchanged() {
    let (_dir, mut client) = setup_fridge(&[]);

    let unicode = common::mcp::run_kg_with_graph(&mut client, GRAPH, "find cafe zaba");
    assert!(
        !McpClient::tool_is_error(&unicode),
        "{}",
        McpClient::tool_text(&unicode)
    );
    assert!(
        scl_hit_ids(&McpClient::tool_text(&unicode)).contains(&"concept:zaba_cafe".to_owned()),
        "{}",
        McpClient::tool_text(&unicode)
    );

    // Canonical CLI grammar keeps two positional queries independent.
    let canonical = common::mcp::run_kg_with_graph(&mut client, GRAPH, "node find fridge wifi");
    assert!(
        !McpClient::tool_is_error(&canonical),
        "{}",
        McpClient::tool_text(&canonical)
    );
    let text = McpClient::tool_text(&canonical);
    assert!(
        text.contains("? fridge"),
        "first canonical query group: {text}"
    );
    assert!(
        text.contains("? wifi"),
        "second canonical query group: {text}"
    );
}

#[test]
fn legacy_tools_keep_working_alongside_typed_reads() {
    let (_dir, mut client) = setup_fridge(&[]);

    let scripted = common::mcp::run_kg_with_graph(&mut client, GRAPH, "find fridge --limit 2");
    assert!(!McpClient::tool_is_error(&scripted), "{scripted}");
    assert!(
        structured(&scripted)["steps"].is_array(),
        "legacy kg shape retained: {scripted}"
    );

    let schema = client.call_tool("kg_schema", json!({}));
    assert!(!McpClient::tool_is_error(&schema));
    let help = client.call_tool("kg_help", json!({ "domain": "node" }));
    assert!(!McpClient::tool_is_error(&help));
    assert!(!McpClient::tool_text(&help).is_empty());
}
