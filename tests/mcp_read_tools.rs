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
        "budget_bytes",
    ] {
        assert!(
            props.contains_key(expected),
            "kg_find schema missing {expected}"
        );
    }
    let budget_desc = props["budget_bytes"]["description"]
        .as_str()
        .expect("kg_find budget_bytes description");
    assert!(
        budget_desc.contains("bytes") && budget_desc.contains("tokens"),
        "budget description must say bytes and distinguish tokens: {budget_desc}"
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
    for expected in ["id", "graph", "detail", "budget_bytes"] {
        assert!(
            props.contains_key(expected),
            "kg_get schema missing {expected}"
        );
    }
    let budget_desc = props["budget_bytes"]["description"]
        .as_str()
        .expect("kg_get budget_bytes description");
    assert!(
        budget_desc.contains("bytes") && budget_desc.contains("tokens"),
        "budget description must say bytes and distinguish tokens: {budget_desc}"
    );
}

#[test]
fn find_and_get_one_call_without_graph_selection() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let before = graph_bytes(dir.path());

    let found = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "budget_bytes": 16384 }),
    );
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
    // Omitted match selects agent mode, which includes ordinary Features
    // by default and carries a truthful match_reason per hit.
    assert!(
        hits.iter().any(|h| h["id"] == "feature:fridge_debug"),
        "agent default includes Features: {body}"
    );
    assert!(
        hits.iter().all(|h| h["match_reason"] == "direct_all"),
        "agent hits carry match_reason: {body}"
    );
    // Explicit ranked keeps the previous behavior: Features excluded by
    // default and no match_reason on the wire.
    let ranked = client.call_tool("kg_find", json!({ "query": "fridge", "match": "ranked" }));
    assert!(!McpClient::tool_is_error(&ranked), "{ranked}");
    let ranked_body = structured(&ranked).clone();
    let ranked_hits = ranked_body["hits"].as_array().expect("ranked hits");
    assert!(
        !ranked_hits
            .iter()
            .any(|h| h["id"] == "feature:fridge_debug"),
        "explicit ranked excludes Features by default: {ranked_body}"
    );
    assert!(
        ranked_hits.iter().all(|h| h.get("match_reason").is_none()),
        "explicit ranked has no match_reason: {ranked_body}"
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

    let all = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "limit": 20, "budget_bytes": 16384 }),
    );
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
        json!({ "query": "fridge", "match": "ranked", "limit": 20, "include_features": true }),
    );
    assert!(!McpClient::tool_is_error(&typed), "{typed}");
    assert_eq!(hit_ids_scores(structured(&typed)), cli_ranked);

    // Explicit ranked typed default (features excluded) == CLI --exclude-features.
    // (Omitted typed match is agent mode instead; see unit/integration defaults.)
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
    let typed_default = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "match": "ranked", "limit": 20 }),
    );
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
    let compact_sources = node["sources"].as_array().map(|s| s.len()).unwrap_or(0);
    assert!(
        compact_sources <= 1,
        "compact keeps at most one source: {node}"
    );
    for full_only in ["aliases", "notes", "relations"] {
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

// ---------------------------------------------------------------------------
// sprint 015: hard UTF-8 byte budgets on the complete typed tool result
// ---------------------------------------------------------------------------

/// Bytes of the complete MCP tool result object (`content`,
/// `structuredContent`, `isError`, metadata), excluding the JSON-RPC
/// envelope. This is exactly what the server budgets.
fn result_bytes(response: &Value) -> usize {
    serde_json::to_vec(&response["result"])
        .expect("serialize complete tool result")
        .len()
}

fn assert_within_budget(response: &Value, budget: usize, label: &str) {
    let bytes = result_bytes(response);
    assert!(
        bytes <= budget,
        "{label}: complete result is {bytes} bytes, budget {budget}: {response}"
    );
}

fn assert_text_mirrors_structured(response: &Value) {
    let body = structured(response);
    let text: Value = serde_json::from_str(&McpClient::tool_text(response))
        .expect("tool text must be compact JSON");
    assert_eq!(
        &text, body,
        "text must be the same compact DTO as structuredContent"
    );
}

/// A node whose description, facts, aliases and sources all exceed a single
/// compact snippet, including multi-byte scalar values and JSON escapes.
fn add_bulky_node(cwd: &Path) {
    let description = format!(
        "{} \"quoted\" \\ path with café and 🚀 evidence",
        "é".repeat(400)
    );
    let facts: Vec<String> = (0..6)
        .map(|index| format!("fact {index}: {}", "💾 data ".repeat(24)))
        .collect();
    let sources: Vec<String> = (0..4)
        .map(|index| format!("docs/evidence/source-{index}.md"))
        .collect();
    let mut args: Vec<String> = vec![
        "graph".to_owned(),
        GRAPH.to_owned(),
        "node".to_owned(),
        "add".to_owned(),
        "concept:bulky_node".to_owned(),
        "--type".to_owned(),
        "Concept".to_owned(),
        "--name".to_owned(),
        "Bulky Node".to_owned(),
        "--description".to_owned(),
        description,
        "--alias".to_owned(),
        "bulk".to_owned(),
    ];
    for fact in &facts {
        args.push("--fact".to_owned());
        args.push(fact.clone());
    }
    for source in &sources {
        args.push("--source".to_owned());
        args.push(source.clone());
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_kg_cli(cwd, &refs);
}

#[test]
fn typed_reads_default_to_hard_byte_budgets_with_explicit_bounds() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let before = graph_bytes(dir.path());

    let found = client.call_tool("kg_find", json!({ "query": "fridge", "limit": 20 }));
    assert!(!McpClient::tool_is_error(&found), "{found}");
    assert_within_budget(&found, 1200, "kg_find default");
    assert_text_mirrors_structured(&found);

    let got = client.call_tool(
        "kg_get",
        json!({ "id": "concept:smart_fridge", "detail": "full" }),
    );
    assert!(!McpClient::tool_is_error(&got), "{got}");
    assert_within_budget(&got, 3000, "kg_get default");
    assert_text_mirrors_structured(&got);

    let tight = client.call_tool(
        "kg_find",
        json!({ "query": "zzz-no-such-term", "limit": 20, "budget_bytes": 512 }),
    );
    assert!(!McpClient::tool_is_error(&tight), "{tight}");
    assert_within_budget(&tight, 512, "kg_find explicit minimum");
    assert_eq!(
        structured(&tight)["returned"],
        0,
        "minimum budget fits a no-match response"
    );

    let roomy = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "limit": 20, "budget_bytes": 16384 }),
    );
    assert!(!McpClient::tool_is_error(&roomy), "{roomy}");
    assert_within_budget(&roomy, 16384, "kg_find explicit maximum");

    let tight_get = client.call_tool(
        "kg_get",
        json!({ "id": "concept:smart_fridge", "budget_bytes": 512 }),
    );
    assert!(!McpClient::tool_is_error(&tight_get), "{tight_get}");
    assert_within_budget(&tight_get, 512, "kg_get explicit minimum");

    for bad in [511, 16385, 0, -1, 1_000_000] {
        for (tool, args) in [
            ("kg_find", json!({ "query": "fridge", "budget_bytes": bad })),
            (
                "kg_get",
                json!({ "id": "concept:smart_fridge", "budget_bytes": bad }),
            ),
        ] {
            let response = client.call_tool(tool, args);
            assert_typed_error(&response, "invalid_argument");
        }
    }

    assert_eq!(
        graph_bytes(dir.path()),
        before,
        "budgeted reads must not change graph bytes"
    );
}

#[test]
fn oversized_unicode_evidence_fits_budget_and_reports_truncation() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    add_bulky_node(dir.path());

    let found = client.call_tool(
        "kg_find",
        json!({ "query": "bulky", "detail": "full", "budget_bytes": 1200 }),
    );
    assert!(!McpClient::tool_is_error(&found), "{found}");
    assert_within_budget(&found, 1200, "unicode find");
    assert_text_mirrors_structured(&found);
    let body = structured(&found).clone();
    let hit = &body["hits"][0];
    assert_eq!(hit["id"], "concept:bulky_node", "{body}");
    let description = hit["description"].as_str().expect("bounded description");
    assert!(
        description.len() <= 160,
        "description snippet is {} bytes: {description}",
        description.len()
    );
    assert!(
        description.ends_with('…'),
        "shortened text is marked: {body}"
    );
    assert_eq!(body["truncated"], true, "{body}");
    assert!(
        !body["truncated_fields"]
            .as_array()
            .expect("truncated_fields")
            .is_empty(),
        "{body}"
    );

    let got = client.call_tool(
        "kg_get",
        json!({ "id": "concept:bulky_node", "detail": "full", "budget_bytes": 1200 }),
    );
    assert!(!McpClient::tool_is_error(&got), "{got}");
    assert_within_budget(&got, 1200, "unicode get");
    assert_text_mirrors_structured(&got);
    let body = structured(&got).clone();
    let description = body["node"]["description"]
        .as_str()
        .expect("bounded description");
    assert!(
        description.len() <= 160,
        "description snippet is {} bytes: {description}",
        description.len()
    );
    assert!(
        body["node"]["omitted"]["facts"].as_u64().unwrap_or(0) > 0,
        "omitted fact count: {body}"
    );
    assert_eq!(body["truncated"], true, "{body}");
}

#[test]
fn insufficient_budget_for_identity_is_a_bounded_coded_error() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let long_id = format!("concept:{}", "x".repeat(300));
    run_kg_cli(
        dir.path(),
        &[
            "graph",
            GRAPH,
            "node",
            "add",
            &long_id,
            "--type",
            "Concept",
            "--name",
            "Quuxmarker",
            "--description",
            "quuxmarker unique identity",
        ],
    );

    let found = client.call_tool(
        "kg_find",
        json!({ "query": long_id, "match": "exact-id", "budget_bytes": 512 }),
    );
    let body = assert_typed_error(&found, "invalid_argument");
    assert_eq!(
        body["error"]["reason"], "response_budget_too_small",
        "{body}"
    );
    assert_within_budget(&found, 512, "too-small identity find error");
    assert!(
        body.get("hits").is_none(),
        "no successful empty page: {body}"
    );

    let got = client.call_tool("kg_get", json!({ "id": long_id, "budget_bytes": 512 }));
    let body = assert_typed_error(&got, "invalid_argument");
    assert_eq!(
        body["error"]["reason"], "response_budget_too_small",
        "{body}"
    );
    assert_within_budget(&got, 512, "too-small identity get error");
}

#[test]
fn budgeted_find_pages_advance_by_returned_and_never_skip_hits() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let padding = "cooling ".repeat(20);
    for index in 0..6 {
        add_node(
            dir.path(),
            &format!("concept:fridge_extra_{index}"),
            &format!("Fridge Extra {index}"),
            &padding,
            &[],
            None,
        );
    }

    let reference = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "limit": 20, "budget_bytes": 16384 }),
    );
    assert!(!McpClient::tool_is_error(&reference), "{reference}");
    let reference = structured(&reference).clone();
    let reference_ids: Vec<String> = reference["hits"]
        .as_array()
        .expect("reference hits")
        .iter()
        .map(|hit| hit["id"].as_str().expect("hit id").to_owned())
        .collect();
    assert!(
        reference_ids.len() > 1,
        "fixture must rank several hits: {reference_ids:?}"
    );
    let total = reference["total"].as_u64().expect("total");

    let mut ids = Vec::new();
    let mut offset = 0u64;
    let mut pages = 0;
    loop {
        let page = client.call_tool(
            "kg_find",
            json!({
                "query": "fridge",
                "limit": 20,
                "offset": offset,
                "budget_bytes": 700,
            }),
        );
        assert!(!McpClient::tool_is_error(&page), "{page}");
        assert_within_budget(&page, 700, "budgeted page");
        let body = structured(&page).clone();
        let hits = body["hits"].as_array().expect("page hits");
        assert_eq!(body["returned"], hits.len(), "{body}");
        assert_eq!(body["offset"], offset, "{body}");
        assert_eq!(body["total"], total, "total is stable across pages: {body}");
        if hits.is_empty() {
            break;
        }
        let next = body["next_offset"].as_u64();
        if hits.len() == 1 && offset + 1 == total {
            assert!(next.is_none(), "no hits remain after the last page: {body}");
        } else {
            assert_eq!(
                next,
                Some(offset + hits.len() as u64),
                "next_offset advances by returned hits: {body}"
            );
        }
        ids.extend(
            hits.iter()
                .map(|hit| hit["id"].as_str().expect("budgeted hit id").to_owned()),
        );
        offset = match next {
            Some(next) => next,
            None => break,
        };
        pages += 1;
        assert!(pages < 100, "paging did not terminate");
    }
    assert!(
        pages > 1,
        "a 700 byte budget must force multiple pages here"
    );
    assert_eq!(
        ids, reference_ids,
        "budget paging never skips an earlier ranked hit"
    );
}

#[test]
fn full_detail_keeps_ranked_identity_scores_and_evidence() {
    let (_dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);

    let compact = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "limit": 20, "budget_bytes": 16384 }),
    );
    let full = client.call_tool(
        "kg_find",
        json!({
            "query": "fridge",
            "limit": 20,
            "detail": "full",
            "budget_bytes": 16384,
        }),
    );
    assert!(!McpClient::tool_is_error(&full), "{full}");
    assert_within_budget(&full, 16384, "full find");
    assert_eq!(
        hit_ids_scores(structured(&compact)),
        hit_ids_scores(structured(&full)),
        "budgeting must not rescore or reorder"
    );
    let body = structured(&full).clone();
    assert!(
        body["hits"]
            .as_array()
            .expect("full hits")
            .iter()
            .any(|hit| hit["facts"].is_array()),
        "full detail adds stored facts: {body}"
    );
    assert_text_mirrors_structured(&full);
}

#[test]
fn tight_full_budget_reports_exact_omitted_counts() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    add_bulky_node(dir.path());

    let reference = client.call_tool(
        "kg_find",
        json!({ "query": "bulky", "detail": "full", "budget_bytes": 16384 }),
    );
    let reference = structured(&reference).clone();
    let reference_hit = &reference["hits"][0];

    let tight = client.call_tool(
        "kg_find",
        json!({ "query": "bulky", "detail": "full", "budget_bytes": 700 }),
    );
    assert!(!McpClient::tool_is_error(&tight), "{tight}");
    assert_within_budget(&tight, 700, "tight full find");
    let body = structured(&tight).clone();
    let hit = &body["hits"][0];
    assert_eq!(hit["id"], reference_hit["id"], "{body}");
    assert_eq!(hit["score"], reference_hit["score"], "{body}");
    assert!(
        hit["omitted"]["facts"].as_u64().unwrap_or(0) > 0,
        "omitted fact count: {body}"
    );
    assert_eq!(body["truncated"], true, "{body}");

    let got = client.call_tool(
        "kg_get",
        json!({ "id": "concept:bulky_node", "detail": "full", "budget_bytes": 900 }),
    );
    assert!(!McpClient::tool_is_error(&got), "{got}");
    assert_within_budget(&got, 900, "tight full get");
    let body = structured(&got).clone();
    assert_eq!(body["node"]["id"], "concept:bulky_node", "{body}");
    assert!(
        body["node"]["omitted"]["facts"].as_u64().unwrap_or(0) > 0,
        "get omitted fact count: {body}"
    );
    assert_eq!(body["truncated"], true, "{body}");

    let compact = client.call_tool("kg_get", json!({ "id": "concept:smart_fridge" }));
    let body = structured(&compact).clone();
    assert_eq!(
        body["node"]["omitted"]["facts"], 1,
        "compact get keeps two of three facts and counts the rest: {body}"
    );
}

#[test]
fn error_results_fit_the_minimum_budget() {
    let (_dir, mut client) = setup_fridge(&[]);

    let missing = client.call_tool("kg_find", json!({ "query": "fridge", "budget_bytes": 512 }));
    let body = assert_typed_error(&missing, "graph_required");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("graph")),
        "{body}"
    );
    assert_within_budget(&missing, 512, "graph_required at 512");

    let huge_graph = "g".repeat(400);
    let bad_graph = client.call_tool(
        "kg_find",
        json!({ "query": "fridge", "graph": huge_graph, "budget_bytes": 512 }),
    );
    assert!(McpClient::tool_is_error(&bad_graph), "{bad_graph}");
    assert_within_budget(&bad_graph, 512, "huge graph error at 512");
    assert_text_mirrors_structured(&bad_graph);

    let huge_id = format!("concept:{}", "z".repeat(400));
    let missing_node = client.call_tool(
        "kg_get",
        json!({ "id": huge_id, "graph": GRAPH, "budget_bytes": 512 }),
    );
    assert!(McpClient::tool_is_error(&missing_node), "{missing_node}");
    assert_within_budget(&missing_node, 512, "huge id error at 512");
    assert_text_mirrors_structured(&missing_node);
}

#[test]
fn budgeted_reads_are_deterministic_and_read_only() {
    let (dir, mut client) = setup_fridge(&[("KG_DEFAULT_GRAPH", GRAPH)]);
    let before = graph_bytes(dir.path());

    for (tool, args) in [
        (
            "kg_find",
            json!({ "query": "fridge", "detail": "full", "budget_bytes": 700 }),
        ),
        (
            "kg_get",
            json!({ "id": "concept:smart_fridge", "detail": "full", "budget_bytes": 900 }),
        ),
    ] {
        let first = client.call_tool(tool, args.clone());
        let second = client.call_tool(tool, args);
        assert!(!McpClient::tool_is_error(&first), "{first}");
        assert_eq!(
            McpClient::tool_text(&first),
            McpClient::tool_text(&second),
            "{tool} text must be deterministic"
        );
        assert_eq!(
            structured(&first),
            structured(&second),
            "{tool} structured result must be deterministic"
        );
    }

    assert_eq!(
        graph_bytes(dir.path()),
        before,
        "one read-only snapshot per call, no writes"
    );
}
