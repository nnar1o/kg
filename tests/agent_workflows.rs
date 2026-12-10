//! Offline acceptance tests for complete agent workflows.
//!
//! Every scenario starts a real `kg` CLI process or a real `kg-mcp` child over
//! stdio in an isolated temporary workspace. No test calls internal graph
//! functions to perform the workflow under test, reads the real user home, or
//! uses a network service or live model.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

use common::mcp::{
    McpClient, create_graph, run_kg, run_kg_text, run_kg_text_with_graph, run_kg_with_graph, setup,
    setup_with_env,
};
use serde_json::{Value, json};
use tempfile::TempDir;

const LEGACY_FIXTURE: &str = "legacy-fridge.json";
const QUALITY_FIXTURE: &str = "quality-graph.json";
const GOLDEN_FIXTURE: &str = "golden.json";

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("agent-workflows")
        .join(name)
}

/// Single-quoted SCL literal for a path interpolated into a script.
/// Unquoted `\` is an SCL escape character, which mangles Windows
/// paths (`D:\a\kg` -> `D:akg`); single quotes stay literal.
fn scl_path(path: &Path) -> String {
    format!("'{}'", path.to_str().expect("utf8 path"))
}

fn graph_file(cwd: &Path, name: &str, ext: &str) -> PathBuf {
    cwd.join(".kg").join("graphs").join(format!("{name}.{ext}"))
}

fn copy_fixture(cwd: &Path, graph: &str, name: &str) {
    let graphs = cwd.join(".kg").join("graphs");
    fs::create_dir_all(&graphs).expect("create graph root");
    fs::copy(fixture_path(name), graphs.join(format!("{graph}.json"))).expect("copy fixture graph");
}

fn run_cli(cwd: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kg"));
    command
        .current_dir(cwd)
        .env("HOME", cwd)
        .env("USERPROFILE", cwd);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.args(args).output().expect("run kg")
}

fn run_cli_ok(cwd: &Path, args: &[&str]) -> String {
    let output = run_cli(cwd, args, &[]);
    assert!(
        output.status.success(),
        "kg {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn json_text(response: &Value) -> Value {
    if let Some(stdout) = McpClient::structured_content(response)
        .and_then(|content| content["steps"].as_array())
        .and_then(|steps| steps.last())
        .and_then(|step| step["stdout"].as_str())
        && let Ok(value) = serde_json::from_str(stdout)
    {
        return value;
    }
    let text = McpClient::tool_text(response);
    let start = text.find(['{', '[']);
    let end = text.rfind(['}', ']']);
    if let (Some(start), Some(end)) = (start, end)
        && start < end
        && let Ok(value) = serde_json::from_str(&text[start..=end])
    {
        return value;
    }
    panic!("tool response is not JSON:\n{text}\nraw: {response}")
}

fn bytes(path: &Path) -> Vec<u8> {
    fs::read(path).expect("read file bytes")
}

/// The single writer lock file the CLI created under the workspace cache.
fn write_lock_file(cwd: &Path) -> PathBuf {
    let cache = cwd.join(".kg").join("cache");
    let mut found: Vec<PathBuf> = fs::read_dir(&cache)
        .unwrap_or_else(|err| panic!("read {}: {err}", cache.display()))
        .map(|entry| entry.expect("cache entry").path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".write.lock"))
        })
        .collect();
    assert_eq!(found.len(), 1, "expected one writer lock in {cache:?}");
    found.pop().expect("one lock path")
}

// ---------------------------------------------------------------------------
// Scenario 1: bootstrap, CRUD, query, validation and reopen
// ---------------------------------------------------------------------------

#[test]
fn workflow_bootstrap_populate_query_validate_and_reopen() {
    let (dir, mut client) = setup();

    let tools = client.list_tools();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(names.len(), 6);
    for expected in [
        "kg",
        "kg_find",
        "kg_get",
        "kg_help",
        "kg_node_add",
        "kg_schema",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }

    let schema = run_kg_text(&mut client, "help schema");
    assert!(schema.contains("Concept"));
    let help = client.call_tool("kg_help", json!({ "domain": "all" }));
    assert!(!McpClient::tool_is_error(&help));
    assert!(McpClient::tool_text(&help).contains("find"));

    create_graph(&mut client, "memory");
    let populate = run_kg_with_graph(
        &mut client,
        "memory",
        r#"add concept:refrigerator --name "Refrigerator" --desc "Keeps food cold" --fact "Runs on 230V" --source "DOC docs/fridge.md" --provenance U --confidence 0.9 --importance 0.8
add feature:door --name "Main Door" --desc "Provides access" --source "DOC docs/fridge.md" --provenance U --confidence 0.9 --importance 0.6
connect concept:refrigerator HAS feature:door
modify concept:refrigerator --fact "Door seal tested""#,
    );
    assert!(
        !McpClient::tool_is_error(&populate),
        "populate script failed: {}",
        McpClient::tool_text(&populate)
    );

    let note = run_kg(
        &mut client,
        r#"kg memory note add concept:refrigerator --text "Reviewed by acceptance workflow" --author tester --created-at "2026-01-02T00:00:00Z""#,
    );
    assert!(
        !McpClient::tool_is_error(&note),
        "note add failed: {}",
        McpClient::tool_text(&note)
    );

    let get = run_kg_text(&mut client, "kg memory node get concept:refrigerator");
    assert!(get.contains("Refrigerator"), "{get}");
    assert!(get.contains("Keeps food cold"), "{get}");
    assert!(get.contains("Runs on 230V"), "{get}");
    assert!(get.contains("Door seal tested"), "{get}");
    assert!(get.contains("HAS") && get.contains("feature:door"), "{get}");

    let find = run_kg_text_with_graph(&mut client, "memory", "find refrigerator");
    assert!(find.contains("concept:refrigerator"), "{find}");

    let notes = run_kg_text(
        &mut client,
        "kg memory note list --node concept:refrigerator",
    );
    assert!(notes.contains("Reviewed by acceptance workflow"), "{notes}");

    let kql = run_kg(&mut client, r#"kg memory kql "node type=Feature" --json"#);
    assert!(!McpClient::tool_is_error(&kql));
    let kql_json = json_text(&kql);
    assert_eq!(kql_json["total"], 1);
    assert_eq!(kql_json["nodes"][0]["id"], "feature:door");

    let check = run_kg_text(&mut client, "kg memory check --errors-only");
    assert!(check.contains("= check"), "{check}");
    assert!(
        !check.contains("concept:refrigerator"),
        "unexpected node error: {check}"
    );

    // Reopen through an export/import round trip and compare semantic content.
    let cwd = dir.path();
    let export = cwd.join("memory-export.json");
    let export_script = format!("kg memory export-json -o {}", scl_path(&export));
    let response = run_kg(&mut client, &export_script);
    assert!(
        !McpClient::tool_is_error(&response),
        "export failed: {}",
        McpClient::tool_text(&response)
    );
    assert!(export.is_file());

    create_graph(&mut client, "memory_copy");
    let import_script = format!("kg memory_copy import-json --input {}", scl_path(&export));
    let response = run_kg(&mut client, &import_script);
    assert!(
        !McpClient::tool_is_error(&response),
        "import failed: {}",
        McpClient::tool_text(&response)
    );
    let copied = run_kg_text(&mut client, "kg memory_copy node get concept:refrigerator");
    assert!(copied.contains("Keeps food cold"), "{copied}");
    assert!(copied.contains("Door seal tested"), "{copied}");
    assert!(
        copied.contains("HAS") && copied.contains("feature:door"),
        "{copied}"
    );
}

// ---------------------------------------------------------------------------
// Scenario 2: graph isolation and explicit scope overrides
// ---------------------------------------------------------------------------

#[test]
fn workflow_graph_scope_never_leaks_between_graphs() {
    let (dir, mut client) = setup();
    for graph in ["alpha", "beta"] {
        create_graph(&mut client, graph);
    }

    let add_alpha = run_kg_with_graph(
        &mut client,
        "alpha",
        r#"add concept:alpha_node --name "Alpha Node" --desc "alpha only" --source "DOC alpha.md""#,
    );
    assert!(!McpClient::tool_is_error(&add_alpha));
    let add_beta = run_kg_with_graph(
        &mut client,
        "beta",
        r#"add concept:beta_node --name "Beta Node" --desc "beta only" --source "DOC beta.md""#,
    );
    assert!(!McpClient::tool_is_error(&add_beta));

    let alpha = run_kg_with_graph(&mut client, "alpha", "find alpha_node");
    assert!(McpClient::tool_text(&alpha).contains("concept:alpha_node"));
    let beta = run_kg_with_graph(&mut client, "beta", "find beta_node");
    assert!(McpClient::tool_text(&beta).contains("concept:beta_node"));

    let leak = run_kg_with_graph(&mut client, "beta", "find alpha_node");
    assert!(!McpClient::tool_is_error(&leak));
    assert!(
        !McpClient::tool_text(&leak).contains("concept:alpha_node"),
        "beta saw alpha node: {}",
        McpClient::tool_text(&leak)
    );

    // `use` overrides the top-level graph for the rest of that script only.
    let override_response =
        run_kg_with_graph(&mut client, "beta", "use alpha; get concept:alpha_node");
    assert!(!McpClient::tool_is_error(&override_response));
    assert!(McpClient::tool_text(&override_response).contains("Alpha Node"));

    let after_override = run_kg_with_graph(&mut client, "beta", "find alpha_node");
    assert!(
        !McpClient::tool_text(&after_override).contains("concept:alpha_node"),
        "scope leaked into a later call: {}",
        McpClient::tool_text(&after_override)
    );

    // A failed operation must not change either graph.
    let alpha_path = graph_file(dir.path(), "alpha", "kg");
    let beta_path = graph_file(dir.path(), "beta", "kg");
    let alpha_before = bytes(&alpha_path);
    let beta_before = bytes(&beta_path);
    let bad = run_kg_with_graph(
        &mut client,
        "beta",
        r#"add concept:bad --name "Bad" --importance 9"#,
    );
    assert!(McpClient::tool_is_error(&bad));
    assert_eq!(bytes(&alpha_path), alpha_before);
    assert_eq!(bytes(&beta_path), beta_before);
}

// ---------------------------------------------------------------------------
// Scenario 3: mixed success/failure in best_effort and strict modes
// ---------------------------------------------------------------------------

#[test]
fn workflow_strict_and_best_effort_report_partial_commits() {
    let (_dir, mut client) = setup();
    create_graph(&mut client, "modes");

    let best_effort = run_kg_with_graph(
        &mut client,
        "modes",
        r#"add concept:first --name "First" --desc "committed before failure" --source "DOC modes.md"
add concept:bad --name "Bad Importance" --importance 9"#,
    );
    assert!(McpClient::tool_is_error(&best_effort));
    let structured = McpClient::structured_content(&best_effort).expect("structured steps");
    let steps = structured["steps"].as_array().expect("steps array");
    assert!(
        steps.iter().any(|step| step["ok"] == true),
        "no committed step: {structured:?}"
    );
    assert!(
        steps.iter().any(|step| step["ok"] == false),
        "no failed step: {structured:?}"
    );
    assert!(
        McpClient::tool_text(&best_effort).contains("importance"),
        "failure detail missing: {}",
        McpClient::tool_text(&best_effort)
    );

    let first = run_kg_with_graph(&mut client, "modes", "get concept:first");
    assert!(McpClient::tool_text(&first).contains("First"));
    let bad = run_kg_with_graph(&mut client, "modes", "get concept:bad");
    assert!(McpClient::tool_is_error(&bad), "failed step committed");

    let strict_missing = run_kg_with_graph(&mut client, "modes", "strict\nadd concept:strict_bad");
    assert!(McpClient::tool_is_error(&strict_missing));
    assert!(
        McpClient::tool_text(&strict_missing).contains("provenance"),
        "strict failure should mention the missing provenance: {}",
        McpClient::tool_text(&strict_missing)
    );
    let strict_bad = run_kg_with_graph(&mut client, "modes", "get concept:strict_bad");
    assert!(McpClient::tool_is_error(&strict_bad));

    let strict_ok = run_kg_with_graph(
        &mut client,
        "modes",
        r#"strict
add concept:strict_ok --name "Strict OK" --desc "complete" --provenance U --confidence 0.9 --importance 0.7 --source "DOC modes.md""#,
    );
    assert!(
        !McpClient::tool_is_error(&strict_ok),
        "strict valid add failed: {}",
        McpClient::tool_text(&strict_ok)
    );
    let strict_ok = run_kg_with_graph(&mut client, "modes", "get concept:strict_ok");
    assert!(McpClient::tool_text(&strict_ok).contains("Strict OK"));
}

// ---------------------------------------------------------------------------
// Scenario 4: legacy read/edit/export/reload, fail-closed and recovery
// ---------------------------------------------------------------------------

#[test]
fn workflow_legacy_data_survives_explicit_edit_and_reload() {
    let (dir, mut client) = setup();
    copy_fixture(dir.path(), "legacy_fridge", LEGACY_FIXTURE);

    let original = run_kg_text(
        &mut client,
        "kg legacy_fridge node get concept:refrigerator",
    );
    assert!(original.contains("Legacy Refrigerator"), "{original}");
    assert!(original.contains("Preserved knowledge"), "{original}");
    assert!(original.contains("keeps food cold"), "{original}");
    assert!(
        !original.contains("feedback_score") && !original.contains("feedback_count"),
        "retired metadata exposed: {original}"
    );

    let generated = run_kg_text(&mut client, "find Generated Legacy");
    assert!(generated.contains("Generated Legacy"), "{generated}");
    let notes = run_kg_text(
        &mut client,
        "kg legacy_fridge note list --node concept:refrigerator",
    );
    assert!(notes.contains("Legacy note preserved"), "{notes}");

    let edit = run_kg_with_graph(
        &mut client,
        "legacy_fridge",
        r#"modify concept:refrigerator --desc "Edited legacy knowledge""#,
    );
    assert!(!McpClient::tool_is_error(&edit));

    let export = dir.path().join("legacy-export.json");
    let response = run_kg(
        &mut client,
        &format!("kg legacy_fridge export-json -o {}", scl_path(&export)),
    );
    assert!(!McpClient::tool_is_error(&response));

    create_graph(&mut client, "legacy_reloaded");
    let response = run_kg(
        &mut client,
        &format!(
            "kg legacy_reloaded import-json --input {}",
            scl_path(&export)
        ),
    );
    assert!(
        !McpClient::tool_is_error(&response),
        "reload failed: {}",
        McpClient::tool_text(&response)
    );
    let reloaded = run_kg_text(
        &mut client,
        "kg legacy_reloaded node get concept:refrigerator",
    );
    assert!(reloaded.contains("Edited legacy knowledge"), "{reloaded}");
    assert!(reloaded.contains("keeps food cold"), "{reloaded}");
    let notes = run_kg_text(
        &mut client,
        "kg legacy_reloaded note list --node concept:refrigerator",
    );
    assert!(notes.contains("Legacy note preserved"), "{notes}");
    let generated = run_kg_text(&mut client, "kg legacy_reloaded find Generated Legacy");
    assert!(generated.contains("Generated Legacy"), "{generated}");
}

#[test]
fn workflow_legacy_redb_graph_reads_edits_and_reloads() {
    let dir = TempDir::new().expect("temp dir");
    fs::write(dir.path().join(".kg.toml"), "backend = \"redb\"\n").expect("write config");
    let mut client = McpClient::spawn(dir.path());

    create_graph(&mut client, "legacy_redb");
    let db = dir.path().join(".kg").join("graphs").join("legacy_redb.db");
    assert!(db.is_file(), "redb graph was not created");
    let import = run_kg(
        &mut client,
        &format!(
            "kg legacy_redb import-json --input {}",
            scl_path(&fixture_path(LEGACY_FIXTURE))
        ),
    );
    assert!(
        !McpClient::tool_is_error(&import),
        "redb import failed: {}",
        McpClient::tool_text(&import)
    );

    let get = run_kg_text(&mut client, "kg legacy_redb node get concept:refrigerator");
    assert!(get.contains("Preserved knowledge"), "{get}");
    assert!(get.contains("keeps food cold"), "{get}");

    let edit = run_kg_with_graph(
        &mut client,
        "legacy_redb",
        r#"modify concept:refrigerator --desc "Edited redb knowledge""#,
    );
    assert!(!McpClient::tool_is_error(&edit));

    let export = dir.path().join("legacy-redb-export.json");
    let response = run_kg(
        &mut client,
        &format!("kg legacy_redb export-json -o {}", scl_path(&export)),
    );
    assert!(!McpClient::tool_is_error(&response));
    create_graph(&mut client, "legacy_redb_copy");
    let response = run_kg(
        &mut client,
        &format!(
            "kg legacy_redb_copy import-json --input {}",
            scl_path(&export)
        ),
    );
    assert!(!McpClient::tool_is_error(&response));
    let reloaded = run_kg_text(
        &mut client,
        "kg legacy_redb_copy node get concept:refrigerator",
    );
    assert!(reloaded.contains("Edited redb knowledge"), "{reloaded}");
    assert!(reloaded.contains("keeps food cold"), "{reloaded}");
}

#[test]
fn workflow_invalid_schema_fails_closed_and_keeps_bytes() {
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path();
    let graph_dir = cwd.join(".kg").join("graphs");
    fs::create_dir_all(&graph_dir).expect("graph dir");
    let broken = graph_dir.join("broken.kg");
    fs::write(&broken, "@ ^:graph_info\nN\n").expect("write broken graph");
    let before = bytes(&broken);

    let output = run_cli(
        cwd,
        &["graph", "broken", "stats"],
        &[("KG_STRICT_FORMAT", "1")],
    );
    assert!(!output.status.success(), "invalid schema was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("failed to parse .kg graph"), "{stderr}");
    assert_eq!(bytes(&broken), before, "failed read rewrote the graph");
}

#[test]
fn workflow_recovers_stale_cache_and_leftover_lock_file() {
    // Stale cache: a newer graph file forces the index to be rebuilt.
    let (dir, mut client) = setup();
    create_graph(&mut client, "cache");
    let response = run_kg_with_graph(
        &mut client,
        "cache",
        r#"add concept:cached --name "Cached" --desc "cache fixture" --source "DOC cache.md""#,
    );
    assert!(!McpClient::tool_is_error(&response));
    let get = run_kg_with_graph(&mut client, "cache", "get concept:cached");
    assert!(!McpClient::tool_is_error(&get));

    let cwd = dir.path();
    let graph = graph_file(cwd, "cache", "kg");
    let index = cwd.join(".kg").join("cache").join("cache.kgindex");
    assert!(index.is_file(), "index was not created");
    fs::write(&index, "corrupt 999\n").expect("corrupt index");
    let file = fs::File::options()
        .write(true)
        .open(&graph)
        .expect("open graph");
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .expect("future mtime");
    drop(file);

    // Reads are non-destructive: a corrupt derived offset index must fall back
    // to a linear lookup and is not rebuilt by a read.
    let get = run_kg_with_graph(&mut client, "cache", "get concept:cached");
    assert!(!McpClient::tool_is_error(&get));
    assert_eq!(
        fs::read_to_string(&index).expect("read corrupt index"),
        "corrupt 999\n"
    );

    // The next explicit mutation publishes a fresh derived index.
    let modified = run_kg_with_graph(
        &mut client,
        "cache",
        r#"modify concept:cached --desc "cache fixture edited""#,
    );
    assert!(!McpClient::tool_is_error(&modified));
    let rebuilt = fs::read_to_string(&index).expect("read rebuilt index");
    assert!(rebuilt.contains("concept:cached "), "{rebuilt}");

    // Leftover lock file: writers serialize on an OS-held lock that the kernel
    // releases when the process dies, so a lock file left behind by a killed
    // writer is inert. It is also deliberately kept on disk (removing it could
    // split ownership between two inodes), so the next write must succeed
    // without touching it.
    let (lock_dir, mut lock_client) = setup_with_env(&[("KG_GRAPH_LOCK_TIMEOUT_MS", "500")]);
    create_graph(&mut lock_client, "locked");
    let add = run_kg_with_graph(
        &mut lock_client,
        "locked",
        r#"add concept:before_lock --name "Before Lock" --desc "first write" --source "DOC lock.md""#,
    );
    assert!(
        !McpClient::tool_is_error(&add),
        "initial write failed: {}",
        McpClient::tool_text(&add)
    );

    let lock_path = write_lock_file(lock_dir.path());
    fs::write(&lock_path, "pid=999999 ts=0\n").expect("simulate dead writer lock");
    let add = run_kg_with_graph(
        &mut lock_client,
        "locked",
        r#"add concept:after_lock --name "After Lock" --desc "recovered" --source "DOC lock.md""#,
    );
    assert!(
        !McpClient::tool_is_error(&add),
        "leftover lock file blocked a write: {}",
        McpClient::tool_text(&add)
    );
    assert!(
        lock_path.is_file(),
        "writer lock file must stay on disk for the next writer"
    );
    let get = run_kg_with_graph(&mut lock_client, "locked", "get concept:after_lock");
    assert!(
        !McpClient::tool_is_error(&get),
        "write after a leftover lock was not persisted: {}",
        McpClient::tool_text(&get)
    );
}

// ---------------------------------------------------------------------------
// Scenario 5: review, explicit edit, re-review and deterministic metrics
// ---------------------------------------------------------------------------

#[test]
fn workflow_review_is_read_only_and_followed_by_explicit_edit() {
    let (dir, mut client) = setup();
    copy_fixture(dir.path(), "review", QUALITY_FIXTURE);
    // Reads must not create a native file; the next explicit mutation migrates
    // the legacy JSON so the primary graph bytes can be compared afterwards.
    let warmup = run_kg_with_graph(&mut client, "review", "get concept:refrigerator");
    assert!(!McpClient::tool_is_error(&warmup));
    let legacy = dir.path().join(".kg").join("graphs").join("review.json");
    let legacy_before = bytes(&legacy);
    assert!(
        !graph_file(dir.path(), "review", "kg").exists(),
        "a read must not migrate a legacy graph"
    );
    run_cli_ok(
        dir.path(),
        &[
            "graph",
            "review",
            "node",
            "modify",
            "concept:refrigerator",
            "--importance",
            "0.7",
        ],
    );
    assert_eq!(
        bytes(&legacy),
        legacy_before,
        "migration must retain source"
    );
    let graph = graph_file(dir.path(), "review", "kg");
    let before = bytes(&graph);

    // Real quality review via MCP (new 2026-01-02 snapshot).
    let review = run_kg_with_graph(
        &mut client,
        "review",
        r#"quality review --as-of 2026-01-02T00:00:00Z --limit 50 --json"#,
    );
    assert!(!McpClient::tool_is_error(&review));
    let report = json_text(&review);
    assert_eq!(report["total_findings"], 9, "unexpected review: {report}");
    assert_eq!(report["shown"], 9);
    assert_eq!(report["counts_by_code"]["MISSING_DESCRIPTION"], 2);
    assert_eq!(report["counts_by_code"]["MISSING_FACTS"], 2);
    assert_eq!(report["counts_by_code"]["SCHEMA_VIOLATION"], 4);
    assert_eq!(report["counts_by_code"]["EDGE_GAP"], 1);
    // Finding shape: code, evidence, question.
    let findings = report["findings"].as_array().expect("findings array");
    let freezer_desc = findings
        .iter()
        .find(|f| f["code"] == "MISSING_DESCRIPTION" && f["node_ids"][0] == "concept:freezer")
        .expect("freezer MISSING_DESCRIPTION finding");
    assert_eq!(freezer_desc["evidence"][0], "field=description");
    assert!(
        freezer_desc["question"]
            .as_str()
            .is_some_and(|q| !q.is_empty())
    );
    assert_eq!(bytes(&graph), before, "review mutated the graph");

    // Retained unrelated findings: ice_maker still missing description/facts.
    assert!(findings.iter().any(|f| {
        f["code"] == "MISSING_DESCRIPTION" && f["node_ids"][0] == "concept:ice_maker"
    }));

    // Expiry: set valid_to in the past via CLI (SCL modify has no valid_to),
    // then review at 2026-01-02 via MCP must flag EXPIRED_VALIDITY.
    run_cli_ok(
        dir.path(),
        &[
            "graph",
            "review",
            "node",
            "modify",
            "concept:refrigerator",
            "--valid-to",
            "2026-01-01",
        ],
    );
    let expired = run_kg_with_graph(
        &mut client,
        "review",
        r#"quality review --as-of 2026-01-02T00:00:00Z --limit 50 --json"#,
    );
    let report = json_text(&expired);
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "EXPIRED_VALIDITY" && f["node_ids"][0] == "concept:refrigerator"),
        "expiry finding missing: {report}"
    );

    // Limit: shown is bounded, total still reports the full count.
    let limited = run_kg_with_graph(
        &mut client,
        "review",
        r#"quality review --as-of 2026-01-02T00:00:00Z --limit 1 --json"#,
    );
    let report = json_text(&limited);
    assert_eq!(report["shown"], 1);
    assert_eq!(report["findings"].as_array().unwrap().len(), 1);
    assert!(report["total_findings"].as_u64().unwrap() > 1);

    // One explicit edit: add description to freezer.
    let edit = run_kg_with_graph(
        &mut client,
        "review",
        r#"modify concept:freezer --description "Stores frozen food""#,
    );
    assert!(!McpClient::tool_is_error(&edit));

    // Re-review at same as_of: only the target finding disappears.
    let review = run_kg_with_graph(
        &mut client,
        "review",
        r#"quality review --as-of 2026-01-02T00:00:00Z --limit 50 --json"#,
    );
    let report = json_text(&review);
    let findings = report["findings"].as_array().unwrap();
    assert!(
        !findings.iter().any(|f| {
            f["code"] == "MISSING_DESCRIPTION" && f["node_ids"][0] == "concept:freezer"
        }),
        "target finding did not disappear: {report}"
    );
    assert!(
        findings.iter().any(|f| {
            f["code"] == "MISSING_DESCRIPTION" && f["node_ids"][0] == "concept:ice_maker"
        }),
        "unrelated finding was lost: {report}"
    );

    // CLI route produces the same report shape.
    let cli_json = run_cli_ok(
        dir.path(),
        &[
            "graph",
            "review",
            "quality",
            "review",
            "--as-of",
            "2026-01-02T00:00:00Z",
            "--limit",
            "50",
            "--json",
        ],
    );
    let cli_report: Value = serde_json::from_str(&cli_json).expect("CLI review JSON");
    assert_eq!(cli_report["counts_by_code"]["MISSING_DESCRIPTION"], 1);
    assert!(cli_report["findings"].as_array().unwrap().iter().any(|f| {
        f["code"] == "MISSING_DESCRIPTION" && f["node_ids"][0] == "concept:ice_maker"
    }));

    // Edit persisted.
    let freezer = run_kg_with_graph(&mut client, "review", "get concept:freezer --full");
    let text = McpClient::tool_text(&freezer);
    assert!(text.contains("Stores frozen food"), "{text}");
}

#[test]
fn workflow_commit_failures_keep_persisted_state() {
    // The graph is created through the CLI without fault injection, so the
    // faulted MCP children start from a known persisted state.
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path().to_path_buf();
    run_cli_ok(&cwd, &["create", "demo"]);
    run_cli_ok(
        &cwd,
        &[
            "graph",
            "demo",
            "node",
            "add",
            "concept:alpha",
            "--type",
            "Concept",
            "--name",
            "Alpha",
            "--description",
            "first",
        ],
    );
    let graph = graph_file(&cwd, "demo", "kg");
    let before = bytes(&graph);

    // pre_commit fault through real MCP: structured io error, no write.
    let mut client = McpClient::spawn_with_env(
        &cwd,
        Duration::from_secs(60),
        &[("KG_FAULT_INJECT", "pre_commit")],
    );
    let failed = run_kg_with_graph(
        &mut client,
        "demo",
        r#"add concept:beta --name "Beta" --desc "must not persist""#,
    );
    assert!(McpClient::tool_is_error(&failed));
    let sc = McpClient::structured_content(&failed).expect("structured error content");
    let step = &sc["steps"][0];
    assert_eq!(step["ok"], false, "{sc}");
    assert_eq!(step["error"]["code"], "io", "{sc}");
    assert_eq!(step["commit"]["status"], "not_committed", "{sc}");
    assert_eq!(
        bytes(&graph),
        before,
        "failed commit changed persisted state"
    );

    // Bounded child lifetime: the faulted child still answers within the
    // harness request timeout instead of hanging or dying.
    let stats = run_kg_with_graph(&mut client, "demo", "stats");
    assert!(!McpClient::tool_is_error(&stats));
    drop(client);

    // event_log fault after commit: the write persists with a warning.
    let mut client = McpClient::spawn_with_env(
        &cwd,
        Duration::from_secs(60),
        &[("KG_FAULT_INJECT", "event_log"), ("KG_EVENT_LOG", "1")],
    );
    let warned = run_kg_with_graph(
        &mut client,
        "demo",
        r#"add concept:gamma --name "Gamma" --desc "persisted with warning""#,
    );
    assert!(!McpClient::tool_is_error(&warned));
    let sc = McpClient::structured_content(&warned).expect("structured commit content");
    let step = &sc["steps"][0];
    assert_eq!(step["commit"]["status"], "committed", "{sc}");
    assert_eq!(
        step["commit"]["warnings"][0]["code"], "event_log_failed",
        "{sc}"
    );
    let after = bytes(&graph);
    assert!(
        after.windows(13).any(|w| w == b"concept:gamma"),
        "warning write not persisted"
    );
    drop(client);

    // Legacy graph + pre_commit fault: a read is non-destructive, an explicit
    // mutation migrates, and a faulted mutation leaves the migrated graph as-is.
    copy_fixture(&cwd, "legacy_fridge", LEGACY_FIXTURE);
    let legacy_json = cwd.join(".kg").join("graphs").join("legacy_fridge.json");
    let legacy_source = bytes(&legacy_json);
    let migrated = run_cli_ok(
        &cwd,
        &[
            "graph",
            "legacy_fridge",
            "node",
            "get",
            "concept:refrigerator",
        ],
    );
    assert!(migrated.contains("Refrigerator"), "{migrated}");
    assert!(
        !graph_file(&cwd, "legacy_fridge", "kg").exists(),
        "read migrated a legacy graph"
    );
    run_cli_ok(
        &cwd,
        &[
            "graph",
            "legacy_fridge",
            "node",
            "modify",
            "concept:refrigerator",
            "--importance",
            "0.7",
        ],
    );
    assert_eq!(
        bytes(&legacy_json),
        legacy_source,
        "migration must retain the source JSON"
    );
    let legacy_graph = graph_file(&cwd, "legacy_fridge", "kg");
    let legacy_before = bytes(&legacy_graph);

    let mut client = McpClient::spawn_with_env(
        &cwd,
        Duration::from_secs(60),
        &[("KG_FAULT_INJECT", "pre_commit")],
    );
    let failed = run_kg_with_graph(
        &mut client,
        "legacy_fridge",
        r#"modify concept:refrigerator --desc "must not persist""#,
    );
    assert!(McpClient::tool_is_error(&failed));
    let sc = McpClient::structured_content(&failed).expect("structured error content");
    assert_eq!(sc["steps"][0]["error"]["code"], "io", "{sc}");
    assert_eq!(
        bytes(&legacy_graph),
        legacy_before,
        "legacy fault changed persisted state"
    );
    drop(client);
}

#[test]
fn workflow_golden_model_metrics_are_deterministic() {
    let (dir, mut client) = setup();
    copy_fixture(dir.path(), "review", QUALITY_FIXTURE);
    let golden = fixture_path(GOLDEN_FIXTURE);
    let script = format!(
        "kg review baseline --mode fuzzy --find-limit 5 --golden {} --json",
        scl_path(&golden)
    );

    let first = run_kg_with_graph(&mut client, "review", &script);
    assert!(
        !McpClient::tool_is_error(&first),
        "baseline failed: {}",
        McpClient::tool_text(&first)
    );
    let first = json_text(&first);
    let golden_first = first["golden"].clone();
    assert_eq!(golden_first["cases"], 3, "{first}");
    assert_eq!(golden_first["hits_any"], 3, "{first}");
    assert_eq!(golden_first["top1_hits"], 3, "{first}");
    assert_eq!(golden_first["hit_rate"], 1.0, "{first}");
    assert_eq!(golden_first["top1_rate"], 1.0, "{first}");
    assert_eq!(golden_first["mrr"], 1.0, "{first}");
    assert_eq!(golden_first["ndcg_at_k"], 1.0, "{first}");

    let second = run_kg_with_graph(&mut client, "review", &script);
    let second = json_text(&second);
    assert_eq!(
        golden_first, second["golden"],
        "metrics are not deterministic"
    );
}

// ---------------------------------------------------------------------------
// Scenario 6: installed CLI/MCP quickstart contract
// ---------------------------------------------------------------------------

#[test]
fn workflow_cli_and_mcp_contract_matches_documented_quickstart() {
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path();

    let version = run_cli_ok(cwd, &["--version"]);
    assert!(version.contains(env!("CARGO_PKG_VERSION")), "{version}");

    let help = run_cli_ok(cwd, &["--help"]);
    for command in ["init", "create", "list", "graph", "help"] {
        assert!(
            help.contains(command),
            "top-level command missing: {command}"
        );
    }

    let graph_help = run_cli_ok(cwd, &["graph", "--help"]);
    for command in [
        "node",
        "edge",
        "note",
        "stats",
        "check",
        "audit",
        "quality",
        "kql",
        "annotate",
        "facts",
        "export-json",
        "import-json",
        "baseline",
    ] {
        assert!(
            graph_help.contains(command),
            "graph command missing: {command}"
        );
    }

    let init = run_cli_ok(cwd, &["init"]);
    assert!(init.contains("create graph"), "{init}");
    assert!(init.contains("validate"), "{init}");
    let mcp_init = run_cli_ok(cwd, &["init", "--target", "mcp"]);
    assert!(mcp_init.contains("kg-mcp"), "{mcp_init}");
    assert!(
        mcp_init.contains("kg_help") && mcp_init.contains("kg_schema"),
        "{mcp_init}"
    );
    let doc_init = run_cli_ok(cwd, &["init", "--target", "doc"]);
    assert!(doc_init.contains("docs/mcp.md"), "{doc_init}");

    // Execute the documented CLI quickstart against the built binary.
    run_cli_ok(cwd, &["create", "contract"]);
    run_cli_ok(
        cwd,
        &[
            "graph",
            "contract",
            "node",
            "add",
            "concept:sample",
            "--type",
            "Concept",
            "--name",
            "Sample",
            "--description",
            "quickstart sample",
            "--provenance",
            "U",
            "--confidence",
            "0.9",
            "--importance",
            "0.5",
            "--created-at",
            "2026-01-01T00:00:00Z",
            "--source",
            "DOC docs/sample.md",
        ],
    );
    assert!(
        run_cli_ok(cwd, &["graph", "contract", "node", "get", "concept:sample"]).contains("Sample")
    );
    assert!(run_cli_ok(cwd, &["graph", "contract", "stats"]).contains("= stats"));
    run_cli_ok(cwd, &["graph", "contract", "check"]);
    run_cli_ok(cwd, &["graph", "contract", "quality", "duplicates"]);
    assert!(
        run_cli_ok(cwd, &["graph", "contract", "kql", "node type=Concept"])
            .contains("concept:sample")
    );
    run_cli_ok(
        cwd,
        &[
            "graph",
            "contract",
            "export-json",
            "-o",
            cwd.join("contract.json").to_str().expect("utf8 path"),
        ],
    );

    // MCP quickstart: exactly the documented six tools, schema and help.
    let (_mcp_dir, mut client) = setup();
    let tools = client.list_tools();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names.len(), 6);
    assert!(
        names.contains(&"kg")
            && names.contains(&"kg_find")
            && names.contains(&"kg_get")
            && names.contains(&"kg_help")
            && names.contains(&"kg_node_add")
            && names.contains(&"kg_schema")
    );
    let schema = client.call_tool("kg_schema", json!({}));
    assert!(!McpClient::tool_is_error(&schema));
    assert!(McpClient::tool_text(&schema).contains("HAS"));
    for domain in ["node", "edge", "graph", "schema", "kql", "script", "all"] {
        let help = client.call_tool("kg_help", json!({ "domain": domain }));
        assert!(
            !McpClient::tool_is_error(&help) && !McpClient::tool_text(&help).is_empty(),
            "kg_help domain {domain} failed"
        );
    }
}

// ---------------------------------------------------------------------------
// Scenario 7: project-aware agent guidance (sprint-015-story-project-aware-agent-guidance)
//
// These are scripted contract cases: they prove the supported tool flow and
// generated guidance, not live LLM compliance. Live compliance is evaluated
// separately in sprint 017.
// ---------------------------------------------------------------------------

const GUIDANCE_FIXTURE: &str = "guidance-contract.json";

/// Compare prose assertions independently of line wrapping.
fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn guidance_fixture() -> Value {
    let path = fixture_path(GUIDANCE_FIXTURE);
    serde_json::from_str(&fs::read_to_string(&path).expect("read guidance fixture"))
        .expect("parse guidance fixture")
}

fn seed_guidance_graphs(client: &mut McpClient, fixture: &Value) {
    let graphs = fixture["graphs"].as_object().expect("fixture graphs");
    for (graph, nodes) in graphs {
        create_graph(client, graph);
        for node in nodes.as_array().expect("fixture nodes") {
            let mut args = node.as_object().expect("node object").clone();
            args.insert("graph".to_owned(), json!(graph));
            let response = client.call_tool("kg_node_add", Value::Object(args));
            assert!(
                !McpClient::tool_is_error(&response),
                "seed {graph} failed: {}",
                McpClient::tool_text(&response)
            );
        }
    }
}

fn typed_hits(response: &Value) -> Vec<String> {
    McpClient::structured_content(response)
        .and_then(|content| content["hits"].as_array())
        .map(|hits| {
            hits.iter()
                .filter_map(|hit| hit["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn guidance_routes_project_host_and_general_to_matching_graph() {
    let fixture = guidance_fixture();
    let (_dir, mut client) = setup();
    seed_guidance_graphs(&mut client, &fixture);

    let routes = fixture["routes"].as_array().expect("routes");
    assert_eq!(routes.len(), 3, "fixture must cover all three domains");

    for route in routes {
        let domain = route["domain"].as_str().expect("domain");
        let graph = route["graph"].as_str().expect("graph");
        let query = route["query"].as_str().expect("query");
        let expected_id = route["expected_id"].as_str().expect("expected id");
        let wrong_graph = route["wrong_graph"].as_str().expect("wrong graph");

        // One direct lookup in the domain graph: no list/schema/help call.
        let response = client.call_tool("kg_find", json!({ "query": query, "graph": graph }));
        assert!(
            !McpClient::tool_is_error(&response),
            "{domain} lookup failed: {}",
            McpClient::tool_text(&response)
        );
        assert!(
            typed_hits(&response).iter().any(|id| id == expected_id),
            "{domain} graph {graph} did not return {expected_id}: {}",
            McpClient::tool_text(&response)
        );

        // The wrong graph must not satisfy the domain query.
        let wrong = client.call_tool("kg_find", json!({ "query": query, "graph": wrong_graph }));
        assert!(!McpClient::tool_is_error(&wrong));
        assert!(
            !typed_hits(&wrong).iter().any(|id| id == expected_id),
            "{domain} knowledge leaked into {wrong_graph}"
        );
    }
}

#[test]
fn guidance_no_match_is_successful_and_no_memory_task_plans_no_call() {
    let fixture = guidance_fixture();
    let (_dir, mut client) = setup();
    seed_guidance_graphs(&mut client, &fixture);

    let no_match = &fixture["no_match"];
    let graph = no_match["graph"].as_str().expect("graph");
    let query = no_match["query"].as_str().expect("query");
    let alternate = no_match["alternate_query"].as_str().expect("alternate");

    // Initial relevant search plus at most one reformulation: both succeed.
    for text in [query, alternate] {
        let response = client.call_tool("kg_find", json!({ "query": text, "graph": graph }));
        assert!(
            !McpClient::tool_is_error(&response),
            "a no-match must stay successful: {}",
            McpClient::tool_text(&response)
        );
        let content = McpClient::structured_content(&response).expect("typed content");
        assert_eq!(content["returned"], 0, "{content}");
        assert_eq!(content["status"], "ok", "{content}");
    }

    // The scripted contract for a task with no plausible memory is zero calls.
    assert_eq!(fixture["no_memory"]["expected_tool_calls"], 0);

    let template = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/agents-kg-template.md"),
    )
    .expect("read agent template");
    let template = normalized(&template);
    assert!(
        template.contains("Skip KG only when no memory is plausible"),
        "template must scope the skip rule to plausible memory"
    );
    assert!(
        template.contains("At most one reformulation"),
        "template must bound retries"
    );
}

#[test]
fn guidance_repairs_a_missing_graph_once_from_valid_hints() {
    let fixture = guidance_fixture();
    let (_dir, mut client) = setup();
    seed_guidance_graphs(&mut client, &fixture);

    let response = client.call_tool(
        "kg_find",
        json!({ "query": "kernel lts", "graph": "missing_graph_xyz" }),
    );
    assert!(McpClient::tool_is_error(&response));
    let content = McpClient::structured_content(&response).expect("typed error");
    let error = &content["error"];
    assert_eq!(error["code"], "not_found", "{error}");
    assert_eq!(error["reason"], "graph_not_found", "{error}");
    assert_eq!(error["recovery"]["action"], "select_graph", "{error}");
    let hints = error["recovery"]["graphs"]
        .as_array()
        .expect("bounded graph hints");
    assert!(
        hints.iter().any(|name| name == "host_demo"),
        "hints must list the selectable host graph: {error}"
    );

    // One explicit correction using a returned hint; no guessed graph.
    let chosen = hints
        .iter()
        .find(|name| name.as_str() == Some("host_demo"))
        .and_then(Value::as_str)
        .expect("host hint");
    let corrected = client.call_tool("kg_find", json!({ "query": "kernel lts", "graph": chosen }));
    assert!(!McpClient::tool_is_error(&corrected));
    assert!(
        typed_hits(&corrected)
            .iter()
            .any(|id| id == "convention:kernel_lts")
    );
}

#[test]
fn guidance_uses_one_corrected_attempt_after_a_deterministic_failure() {
    let fixture = guidance_fixture();
    let (_dir, mut client) = setup();
    seed_guidance_graphs(&mut client, &fixture);

    let recovery = &fixture["failure_recovery"];
    let graph = recovery["graph"].as_str().expect("graph");
    let bad_script = recovery["bad_script"].as_str().expect("bad script");
    let corrected_script = recovery["corrected_script"]
        .as_str()
        .expect("corrected script");

    let failed = run_kg_with_graph(&mut client, graph, bad_script);
    assert!(McpClient::tool_is_error(&failed));
    let steps = McpClient::structured_content(&failed).expect("steps")["steps"]
        .as_array()
        .expect("steps array")
        .clone();
    let error = steps
        .iter()
        .find(|step| !step["error"].is_null())
        .expect("error step")["error"]
        .clone();
    assert_eq!(error["reason"], recovery["expected_reason"], "{error}");
    assert_eq!(error["recovery"]["action"], "correct_arguments", "{error}");

    // Exactly one corrected call with changed arguments, then verify.
    let corrected = run_kg_with_graph(&mut client, graph, corrected_script);
    assert!(
        !McpClient::tool_is_error(&corrected),
        "corrected call failed: {}",
        McpClient::tool_text(&corrected)
    );
    let fetched = client.call_tool(
        "kg_get",
        json!({ "id": recovery["expected_id"], "graph": graph }),
    );
    assert!(!McpClient::tool_is_error(&fetched));
    assert!(
        McpClient::tool_text(&fetched).contains("New issue"),
        "corrected mutation was not persisted: {}",
        McpClient::tool_text(&fetched)
    );
}

#[test]
fn guidance_delegated_review_template_is_read_only_and_verifies_diff() {
    let template = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/agents-kg-template.md"),
    )
    .expect("read agent template");
    let template = normalized(&template);
    for needle in [
        "Delegated review / subagent prompt",
        "kg_find",
        "current source",
        "actual diff",
        "never repeat identical arguments",
        "Do not save speculative review findings",
    ] {
        assert!(template.contains(needle), "template missing: {needle}");
    }

    // A scripted review performs only typed reads; the graph stays unchanged.
    let fixture = guidance_fixture();
    let (dir, mut client) = setup();
    seed_guidance_graphs(&mut client, &fixture);
    let graph = fixture["delegated_review"]["graph"]
        .as_str()
        .expect("review graph");
    let path = graph_file(dir.path(), graph, "kg");
    let before = bytes(&path);

    let found = client.call_tool(
        "kg_find",
        json!({
            "query": fixture["delegated_review"]["query"],
            "graph": graph
        }),
    );
    assert!(!McpClient::tool_is_error(&found));
    let fetched = client.call_tool(
        "kg_get",
        json!({
            "id": fixture["delegated_review"]["expected_id"],
            "graph": graph,
            "detail": "full"
        }),
    );
    assert!(!McpClient::tool_is_error(&fetched));

    let after = bytes(&path);
    assert_eq!(before, after, "delegated review must not write the graph");
}

fn assert_copyable_tool_calls(template: &str) {
    let mut seen = std::collections::BTreeSet::new();
    for line in template.lines().map(str::trim) {
        for tool in ["kg_find", "kg_get", "kg_node_add", "kg"] {
            let Some(rest) = line.strip_prefix(&format!("{tool}(")) else {
                continue;
            };
            let Some(payload) = rest.strip_suffix(')') else {
                continue;
            };
            let parsed: Value = serde_json::from_str(payload)
                .unwrap_or_else(|error| panic!("copyable call is not valid JSON: {line}: {error}"));
            let object = parsed.as_object().expect("object arguments");
            match tool {
                "kg_find" => {
                    assert!(object["query"].is_string(), "kg_find needs query: {line}");
                }
                "kg_get" => {
                    assert!(object["id"].is_string(), "kg_get needs id: {line}");
                }
                "kg_node_add" => {
                    for field in [
                        "id",
                        "type",
                        "name",
                        "description",
                        "domain_area",
                        "provenance",
                        "sources",
                    ] {
                        assert!(
                            !object[field].is_null(),
                            "kg_node_add needs {field}: {line}"
                        );
                    }
                }
                "kg" => {
                    assert!(object["script"].is_string(), "kg needs script: {line}");
                }
                _ => unreachable!(),
            }
            seen.insert(tool);
        }
    }
    for tool in ["kg_find", "kg_get", "kg_node_add", "kg"] {
        assert!(seen.contains(tool), "template has no copyable {tool} call");
    }
}

#[test]
fn guidance_generated_prompts_are_registered_and_route_domains() {
    let dir = TempDir::new().expect("temp dir");
    let cwd = dir.path();

    let init = run_cli_ok(cwd, &["init", "--target", "mcp"]);
    for needle in [
        "project",
        "host",
        "general",
        "kg_find",
        "kg_node_add",
        "no automatic indexing",
        "agents-kg-template.md",
    ] {
        assert!(
            init.contains(needle),
            "kg init --target mcp missing {needle}: {init}"
        );
    }
    assert!(
        !init.contains("Start with `kg_schema`"),
        "generated guidance still mandates schema discovery: {init}"
    );
    assert!(
        !init.contains("First call `kg_schema`"),
        "generated guidance still mandates schema discovery: {init}"
    );

    let template = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/agents-kg-template.md"),
    )
    .expect("read agent template");
    assert_copyable_tool_calls(&template);

    let (_dir, mut client) = setup();
    let version = client.init_response()["result"]["serverInfo"]["version"]
        .as_str()
        .expect("serverInfo.version")
        .to_owned();
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION"),
        "initialized server version must match the connected binary"
    );
    let tools = client.list_tools();
    let mut tool_names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    tool_names.sort_unstable();
    assert_eq!(
        tool_names,
        vec![
            "kg",
            "kg_find",
            "kg_get",
            "kg_help",
            "kg_node_add",
            "kg_schema"
        ],
        "tools/list must match the documented inventory"
    );
    let instructions = client.init_response()["result"]["instructions"]
        .as_str()
        .expect("server instructions")
        .to_owned();
    for needle in ["project", "host", "general", "kg_find", "no-match"] {
        assert!(
            instructions.contains(needle),
            "server instructions missing {needle}: {instructions}"
        );
    }
    assert!(
        !instructions.contains("Use kg_schema to discover"),
        "server instructions still mandate schema discovery: {instructions}"
    );

    let prompts = client.send_request("prompts/list", None);
    let names: Vec<&str> = prompts["result"]["prompts"]
        .as_array()
        .expect("prompts")
        .iter()
        .filter_map(|prompt| prompt["name"].as_str())
        .collect();
    assert!(names.contains(&"kg_workflow_prompt"), "{prompts}");
    assert_eq!(names.len(), 2, "unexpected prompt inventory: {prompts}");

    let workflow = client.send_request(
        "prompts/get",
        Some(json!({
            "name": "kg_workflow_prompt",
            "arguments": { "graph": "project_demo", "goal": "fix the login timeout" }
        })),
    );
    let text = workflow["result"]["messages"][0]["content"]["text"]
        .as_str()
        .expect("prompt text")
        .to_owned();
    for needle in [
        "kg_find",
        "kg_get",
        "no match",
        "reformulated",
        "error.recovery",
    ] {
        assert!(
            text.contains(needle),
            "workflow prompt missing {needle}: {text}"
        );
    }
    assert!(
        !text.contains("First call") && !text.contains("first call"),
        "workflow prompt still demands a mandatory first discovery call: {text}"
    );
}

#[test]
fn guidance_cross_session_typed_create_read_and_note_reuse() {
    let fixture = guidance_fixture();
    let (dir, mut client) = setup();
    let cross = &fixture["cross_session"];
    let graph = cross["graph"].as_str().expect("graph");
    let id = cross["id"].as_str().expect("id");
    create_graph(&mut client, graph);

    // First session: avoid a duplicate, then create with typed fields.
    let before = client.call_tool(
        "kg_find",
        json!({ "query": "session store", "graph": graph }),
    );
    assert!(!McpClient::tool_is_error(&before));
    assert!(typed_hits(&before).is_empty());

    let mut args = cross["node"].as_object().expect("node").clone();
    args.insert("graph".to_owned(), json!(graph));
    args.insert("id".to_owned(), json!(id));
    let created = client.call_tool("kg_node_add", Value::Object(args));
    assert!(
        !McpClient::tool_is_error(&created),
        "typed create failed: {}",
        McpClient::tool_text(&created)
    );

    let note = cross["note"].as_str().expect("note");
    let attached = run_kg_with_graph(
        &mut client,
        graph,
        &format!("note add {id} --text \"{note}\" --author tester"),
    );
    assert!(
        !McpClient::tool_is_error(&attached),
        "note add failed: {}",
        McpClient::tool_text(&attached)
    );
    drop(client);

    // Independent session: the verified evidence is reusable.
    let mut reopened = McpClient::spawn(dir.path());
    let fetched = reopened.call_tool(
        "kg_get",
        json!({ "id": id, "graph": graph, "detail": "full" }),
    );
    assert!(!McpClient::tool_is_error(&fetched));
    let content = McpClient::structured_content(&fetched).expect("typed get");
    let node = &content["node"];
    assert_eq!(node["id"], id, "{content}");
    assert_eq!(node["facts"][0], "Cross-session evidence fact", "{content}");
    assert_eq!(node["sources"][0], "DOC docs/auth/session.md", "{content}");
    let notes = node["notes"].as_array().expect("notes");
    assert!(
        notes.iter().any(|entry| entry["body"] == note),
        "note did not survive the session: {content}"
    );
}
