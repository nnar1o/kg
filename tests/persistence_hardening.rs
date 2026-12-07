//! End-to-end coverage for the persistence hardening work: process-safe
//! locking, validation before persistence, the commit boundary and versioned
//! derived caches.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use assert_cmd::cargo::cargo_bin;
use tempfile::TempDir;

fn run_with(cwd: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(cargo_bin("kg"));
    command
        .current_dir(cwd)
        .env("HOME", cwd)
        .env_remove("KG_FAULT_INJECT")
        .env_remove("KG_GRAPH_LOCK_TIMEOUT_MS")
        .env_remove("KG_EVENT_LOG")
        .args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run kg")
}

fn run_ok(cwd: &Path, args: &[&str], envs: &[(&str, &str)]) -> String {
    let output = run_with(cwd, args, envs);
    assert!(
        output.status.success(),
        "kg {args:?} failed\nstderr: {}\nstdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn create_graph(cwd: &Path, name: &str) {
    run_ok(cwd, &["create", name], &[]);
}

fn graph_path(cwd: &Path, name: &str, ext: &str) -> PathBuf {
    cwd.join(".kg").join("graphs").join(format!("{name}.{ext}"))
}

fn cache_path(cwd: &Path, file: &str) -> PathBuf {
    cwd.join(".kg").join("cache").join(file)
}

fn add_node(cwd: &Path, graph: &str, id: &str, name: &str) {
    run_ok(
        cwd,
        &[
            "graph", graph, "node", "add", id, "--type", "Concept", "--name", name,
        ],
        &[],
    );
}

fn bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn write_invalid_import(cwd: &Path) -> PathBuf {
    let mut graph = kg::GraphFile::new("broken-import");
    graph.nodes.push(kg::Node {
        id: "concept:alpha".to_owned(),
        r#type: "Concept".to_owned(),
        name: "Alpha".to_owned(),
        properties: kg::NodeProperties::default(),
        source_files: vec!["DOC test".to_owned()],
    });
    graph.edges.push(kg::Edge {
        source_id: "concept:alpha".to_owned(),
        relation: "USES".to_owned(),
        target_id: "concept:missing".to_owned(),
        properties: kg::EdgeProperties::default(),
    });
    let path = cwd.join("broken-import.json");
    fs::write(
        &path,
        serde_json::to_string_pretty(&graph).expect("serialize"),
    )
    .expect("write import");
    path
}

// ---------------------------------------------------------------------------
// Locking
// ---------------------------------------------------------------------------

/// Helper process body used by the lock tests: take the writer lock, signal
/// readiness, then wait to be killed.
#[test]
#[ignore]
fn hold_lock_helper() {
    let Ok(path) = std::env::var("KG_TEST_LOCK_PATH") else {
        return;
    };
    let ready = std::env::var("KG_TEST_LOCK_READY").expect("ready path");
    let _lock = kg::acquire_graph_write_lock(Path::new(&path)).expect("helper lock");
    fs::write(&ready, b"ready").expect("write ready marker");
    std::thread::sleep(Duration::from_secs(120));
}

struct LockHolder {
    child: Child,
}

impl LockHolder {
    fn spawn(cwd: &Path, graph: &Path) -> Self {
        let ready = cwd.join("lock-ready");
        let child = Command::new(std::env::current_exe().expect("test exe"))
            .args(["--ignored", "--exact", "hold_lock_helper", "--nocapture"])
            .current_dir(cwd)
            .env("KG_TEST_LOCK_PATH", graph)
            .env("KG_TEST_LOCK_READY", &ready)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn lock helper");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.exists() {
            assert!(Instant::now() < deadline, "lock helper never became ready");
            std::thread::sleep(Duration::from_millis(20));
        }
        Self { child }
    }

    fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn terminated_writer_releases_lock_for_the_next_writer() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "locked");
    let graph = graph_path(cwd, "locked", "kg");

    let holder = LockHolder::spawn(cwd, &graph);

    let blocked = run_with(
        cwd,
        &[
            "graph",
            "locked",
            "node",
            "add",
            "concept:blocked",
            "--type",
            "Concept",
            "--name",
            "Blocked",
        ],
        &[("KG_GRAPH_LOCK_TIMEOUT_MS", "250")],
    );
    assert!(!blocked.status.success(), "contended writer must time out");
    assert!(
        String::from_utf8_lossy(&blocked.stderr).contains("locked by another process"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&blocked.stderr)
    );

    holder.kill();

    run_ok(
        cwd,
        &[
            "graph",
            "locked",
            "node",
            "add",
            "concept:recovered",
            "--type",
            "Concept",
            "--name",
            "Recovered",
        ],
        &[("KG_GRAPH_LOCK_TIMEOUT_MS", "5000")],
    );
    let found = run_ok(
        cwd,
        &["graph", "locked", "node", "get", "concept:recovered"],
        &[],
    );
    assert!(found.contains("concept:recovered"));
}

#[test]
fn two_blocked_writers_both_keep_their_change() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "shared");
    let graph = graph_path(cwd, "shared", "kg");
    let holder = LockHolder::spawn(cwd, &graph);

    let spawn_writer = |id: &'static str, name: &'static str| {
        let mut command = Command::new(cargo_bin("kg"));
        command
            .current_dir(cwd)
            .env("HOME", cwd)
            .env("KG_GRAPH_LOCK_TIMEOUT_MS", "20000")
            .args([
                "graph", "shared", "node", "add", id, "--type", "Concept", "--name", name,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.spawn().expect("spawn writer")
    };

    let first = spawn_writer("concept:first", "First");
    let second = spawn_writer("concept:second", "Second");
    std::thread::sleep(Duration::from_millis(300));
    holder.kill();

    for child in [first, second] {
        let output = child.wait_with_output().expect("writer output");
        assert!(
            output.status.success(),
            "writer failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let loaded = kg::GraphFile::load(&graph).expect("load graph");
    assert!(loaded.node_by_id("concept:first").is_some());
    assert!(loaded.node_by_id("concept:second").is_some());
}

#[test]
fn same_basename_in_another_directory_is_not_blocked() {
    let left = tempfile::tempdir().expect("left");
    let right = tempfile::tempdir().expect("right");
    create_graph(left.path(), "graph");
    create_graph(right.path(), "graph");

    let holder = LockHolder::spawn(left.path(), &graph_path(left.path(), "graph", "kg"));
    run_ok(
        right.path(),
        &[
            "graph",
            "graph",
            "node",
            "add",
            "concept:right",
            "--type",
            "Concept",
            "--name",
            "Right",
        ],
        &[("KG_GRAPH_LOCK_TIMEOUT_MS", "1000")],
    );
    holder.kill();
}

// ---------------------------------------------------------------------------
// Reads and migration
// ---------------------------------------------------------------------------

#[test]
fn current_format_read_does_not_rewrite_the_graph() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "reads");
    add_node(cwd, "reads", "concept:alpha", "Alpha");
    let graph = graph_path(cwd, "reads", "kg");
    let before = bytes(&graph);

    run_ok(cwd, &["graph", "reads", "stats"], &[]);
    run_ok(cwd, &["graph", "reads", "node", "find", "alpha"], &[]);

    assert_eq!(before, bytes(&graph), "reads must not rewrite the graph");
}

#[test]
fn legacy_read_upgrades_under_lock_and_then_stays_stable() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    let graph = graph_path(cwd, "legacy", "kg");
    fs::create_dir_all(graph.parent().expect("parent")).expect("graph dir");
    let legacy = "@ K:legacy\nN Legacy\nD Desc\nV 0.5\nP U\nS docs/a.md\n";
    fs::write(&graph, legacy).expect("write legacy");

    let stats = run_ok(cwd, &["graph", "legacy", "stats"], &[]);
    assert!(stats.contains("nodes:"), "unexpected stats: {stats}");
    let upgraded = fs::read_to_string(&graph).expect("read upgraded graph");
    assert!(
        upgraded.contains("graph_info"),
        "legacy graph was not upgraded: {upgraded}"
    );
    let after_upgrade = bytes(&graph);

    run_ok(cwd, &["graph", "legacy", "stats"], &[]);
    assert_eq!(
        after_upgrade,
        bytes(&graph),
        "a current-format read must not rewrite the graph"
    );

    let found = run_ok(
        cwd,
        &["graph", "legacy", "node", "get", "concept:legacy"],
        &[],
    );
    assert!(found.contains("Legacy"));
}

#[test]
fn first_mutation_of_a_legacy_graph_does_not_stall_on_its_own_lock() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    let graph = graph_path(cwd, "legacymut", "kg");
    fs::create_dir_all(graph.parent().expect("parent")).expect("graph dir");
    fs::write(
        &graph,
        "@ K:legacy\nN Legacy\nD Desc\nV 0.5\nP U\nS docs/a.md\n",
    )
    .expect("write legacy");

    let started = Instant::now();
    let output = run_with(
        cwd,
        &[
            "graph",
            "legacymut",
            "node",
            "add",
            "concept:added",
            "--type",
            "Concept",
            "--name",
            "Added",
        ],
        &[("KG_GRAPH_LOCK_TIMEOUT_MS", "300")],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&output.stderr).contains("could not be upgraded in place"),
        "the owned lock must be re-entrant: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "unexpected stall: {:?}",
        started.elapsed()
    );

    let upgraded = fs::read_to_string(&graph).expect("read upgraded graph");
    assert!(upgraded.contains("graph_info"));
    let loaded = kg::GraphFile::load(&graph).expect("load graph");
    assert!(loaded.node_by_id("concept:added").is_some());
}

#[test]
fn concurrent_first_reads_migrate_once_without_losing_the_source() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    let graphs = cwd.join(".kg").join("graphs");
    fs::create_dir_all(&graphs).expect("graph dir");
    let json = graphs.join("race.json");
    fs::write(&json, include_str!("../graph-example-fridge.json")).expect("write fixture");
    let json_before = bytes(&json);

    let spawn_reader = || {
        Command::new(cargo_bin("kg"))
            .current_dir(cwd)
            .env("HOME", cwd)
            .args(["graph", "race", "stats"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn reader")
    };
    let first = spawn_reader();
    let second = spawn_reader();
    for child in [first, second] {
        let output = child.wait_with_output().expect("reader output");
        assert!(
            output.status.success(),
            "reader failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    assert!(graphs.join("race.kg").exists(), "migration target missing");
    kg::GraphFile::load(&graphs.join("race.kg")).expect("migrated graph loads");
    assert_eq!(bytes(&json), json_before, "source graph must stay intact");
}

#[test]
fn failed_migration_backup_leaves_the_source_untouched() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    let graphs = cwd.join(".kg").join("graphs");
    fs::create_dir_all(&graphs).expect("graph dir");
    let json = graphs.join("guarded.json");
    fs::write(&json, include_str!("../graph-example-fridge.json")).expect("write fixture");

    let failed = run_with(
        cwd,
        &["graph", "guarded", "stats"],
        &[("KG_FAULT_INJECT", "backup")],
    );
    assert!(
        !failed.status.success(),
        "migration without a backup must fail"
    );
    assert!(!graphs.join("guarded.kg").exists(), "no target on failure");
    assert_eq!(
        bytes(&json),
        fs::read("graph-example-fridge.json").expect("fixture"),
        "source graph must stay intact"
    );

    run_ok(cwd, &["graph", "guarded", "stats"], &[]);
    assert!(graphs.join("guarded.kg").exists());
    assert!(
        cache_path(cwd, "guarded.json.pre-migration.bak").exists(),
        "required migration backup missing"
    );
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

#[test]
fn malformed_schema_fails_closed_and_keeps_the_graph() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "schemagraph");
    let graph = graph_path(cwd, "schemagraph", "kg");
    let before = bytes(&graph);
    fs::write(cwd.join(".kg.schema.toml"), "[node_types\nallowed =").expect("write schema");

    let failed = run_with(
        cwd,
        &[
            "graph",
            "schemagraph",
            "node",
            "add",
            "concept:alpha",
            "--type",
            "Concept",
            "--name",
            "Alpha",
        ],
        &[],
    );
    assert!(
        !failed.status.success(),
        "malformed schema must fail the write"
    );
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(
        stderr.contains(".kg.schema.toml"),
        "error must name the schema path: {stderr}"
    );
    assert_eq!(before, bytes(&graph), "graph must be unchanged");
    run_ok(cwd, &["graph", "schemagraph", "stats"], &[]);
}

#[test]
fn unreadable_schema_fails_closed_and_keeps_the_graph() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "schemagraph");
    let graph = graph_path(cwd, "schemagraph", "kg");
    let before = bytes(&graph);
    // A directory cannot be read as TOML, and unlike chmod this stays
    // unreadable even when the tests run as root.
    fs::create_dir(cwd.join(".kg.schema.toml")).expect("create schema dir");

    let failed = run_with(
        cwd,
        &[
            "graph",
            "schemagraph",
            "node",
            "add",
            "concept:alpha",
            "--type",
            "Concept",
            "--name",
            "Alpha",
        ],
        &[],
    );
    assert!(!failed.status.success());
    assert_eq!(before, bytes(&graph));
}

#[test]
fn builtin_checks_apply_without_a_custom_schema() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "imports");
    let graph = graph_path(cwd, "imports", "kg");
    let before = bytes(&graph);
    let import = write_invalid_import(cwd);

    let failed = run_with(
        cwd,
        &[
            "graph",
            "imports",
            "import-json",
            "--input",
            import.to_str().unwrap(),
        ],
        &[],
    );
    assert!(
        !failed.status.success(),
        "dangling reference must be rejected"
    );
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("edge target missing"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&failed.stderr)
    );
    assert_eq!(before, bytes(&graph), "graph must be unchanged");
}

#[test]
fn custom_uniqueness_and_relation_constraints_block_writes() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "strict");
    add_node(cwd, "strict", "concept:alpha", "Same");
    let graph = graph_path(cwd, "strict", "kg");
    fs::write(
        cwd.join(".kg.schema.toml"),
        "[[uniqueness]]\nscope = \"global\"\nfields = [\"type\", \"name\"]\n\n[relations]\nallowed = [\"USES\"]\n",
    )
    .expect("write schema");
    let before = bytes(&graph);

    let duplicate = run_with(
        cwd,
        &[
            "graph",
            "strict",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Same",
        ],
        &[],
    );
    assert!(
        !duplicate.status.success(),
        "duplicate name must be rejected"
    );
    assert_eq!(before, bytes(&graph));

    run_ok(
        cwd,
        &[
            "graph",
            "strict",
            "node",
            "add",
            "concept:gamma",
            "--type",
            "Concept",
            "--name",
            "Gamma",
        ],
        &[],
    );
    let before_edge = bytes(&graph);
    let blocked_relation = run_with(
        cwd,
        &[
            "graph",
            "strict",
            "edge",
            "add",
            "concept:alpha",
            "DEPENDS_ON",
            "concept:gamma",
        ],
        &[],
    );
    assert!(
        !blocked_relation.status.success(),
        "relation outside the schema must be rejected"
    );
    assert_eq!(before_edge, bytes(&graph));

    run_ok(
        cwd,
        &[
            "graph",
            "strict",
            "edge",
            "add",
            "concept:alpha",
            "USES",
            "concept:gamma",
        ],
        &[],
    );
}

#[test]
fn merge_validates_the_final_candidate() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "target");
    add_node(cwd, "target", "concept:alpha", "Alpha");
    let target = graph_path(cwd, "target", "kg");
    let before = bytes(&target);

    let mut source = kg::GraphFile::new("bad-source");
    source.nodes.push(kg::Node {
        id: "concept:bad id".to_owned(),
        r#type: "Concept".to_owned(),
        name: "Bad".to_owned(),
        properties: kg::NodeProperties::default(),
        source_files: vec!["DOC test".to_owned()],
    });
    let source_path = cwd.join("bad-source.json");
    fs::write(
        &source_path,
        serde_json::to_string_pretty(&source).expect("serialize"),
    )
    .expect("write source");

    let failed = run_with(
        cwd,
        &["merge", "target", source_path.to_str().unwrap()],
        &[],
    );
    assert!(
        !failed.status.success(),
        "invalid merge candidate must fail"
    );
    assert_eq!(before, bytes(&target), "merge target must be unchanged");
}

// ---------------------------------------------------------------------------
// Commit boundary and derived data
// ---------------------------------------------------------------------------

#[test]
fn pre_commit_fault_keeps_the_previous_graph_and_history() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "commit");
    add_node(cwd, "commit", "concept:alpha", "Alpha");
    let graph = graph_path(cwd, "commit", "kg");
    let before = bytes(&graph);
    let log = cache_path(cwd, "commit.kg.event.log");
    let log_before = fs::read(&log).unwrap_or_default();

    let failed = run_with(
        cwd,
        &[
            "graph",
            "commit",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[("KG_FAULT_INJECT", "pre_commit"), ("KG_EVENT_LOG", "1")],
    );
    assert!(!failed.status.success(), "pre-commit fault must fail");
    assert_eq!(before, bytes(&graph), "graph must be unchanged");
    let leftover = fs::read_dir(graph.parent().expect("parent"))
        .expect("read graph dir")
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains(".tmp."));
    assert!(!leftover, "failed writes must clean their temp files");
    assert_eq!(
        fs::read(&log).unwrap_or_default(),
        log_before,
        "no history entry for a failed mutation"
    );
}

#[test]
fn event_log_failure_after_commit_is_a_warning_not_a_failure() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "commit");
    add_node(cwd, "commit", "concept:alpha", "Alpha");

    let output = run_with(
        cwd,
        &[
            "graph",
            "commit",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[("KG_FAULT_INJECT", "event_log"), ("KG_EVENT_LOG", "1")],
    );
    assert!(output.status.success(), "committed write must succeed");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("committed but the event log"),
        "expected a committed-with-warning diagnostic: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let loaded = kg::GraphFile::load(&graph_path(cwd, "commit", "kg")).expect("load graph");
    assert!(loaded.node_by_id("concept:beta").is_some());
}

#[test]
fn backup_failure_after_commit_is_a_warning_not_a_failure() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "commit");
    add_node(cwd, "commit", "concept:alpha", "Alpha");

    let output = run_with(
        cwd,
        &[
            "graph",
            "commit",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[("KG_FAULT_INJECT", "backup")],
    );
    assert!(output.status.success(), "committed write must succeed");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("previous backup"),
        "expected a backup warning: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let loaded = kg::GraphFile::load(&graph_path(cwd, "commit", "kg")).expect("load graph");
    assert!(loaded.node_by_id("concept:beta").is_some());
}

#[test]
fn directory_sync_failure_reports_uncertain_durability_after_commit() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "commit");
    add_node(cwd, "commit", "concept:alpha", "Alpha");

    let output = run_with(
        cwd,
        &[
            "graph",
            "commit",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[("KG_FAULT_INJECT", "dir_sync")],
    );
    assert!(output.status.success(), "the commit already happened");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("durability is uncertain"),
        "expected an uncertain-durability diagnostic: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let loaded = kg::GraphFile::load(&graph_path(cwd, "commit", "kg")).expect("load graph");
    assert!(loaded.node_by_id("concept:beta").is_some());
}

#[test]
fn skipped_history_entry_keeps_the_rest_of_the_history_consistent() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let cwd = workspace.path();
    create_graph(cwd, "commit");
    add_node(cwd, "commit", "concept:alpha", "Alpha");
    run_ok(
        cwd,
        &[
            "graph",
            "commit",
            "node",
            "add",
            "concept:gamma",
            "--type",
            "Concept",
            "--name",
            "Gamma",
        ],
        &[("KG_EVENT_LOG", "1")],
    );

    let output = run_with(
        cwd,
        &[
            "graph",
            "commit",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[("KG_FAULT_INJECT", "event_log"), ("KG_EVENT_LOG", "1")],
    );
    assert!(output.status.success());

    let history = run_ok(cwd, &["graph", "commit", "timeline"], &[]);
    assert!(
        history.contains("node.add"),
        "history lost old entries: {history}"
    );
    assert!(
        !history.contains("concept:beta"),
        "a skipped entry must not appear: {history}"
    );
    let loaded = kg::GraphFile::load(&graph_path(cwd, "commit", "kg")).expect("load graph");
    assert!(loaded.node_by_id("concept:beta").is_some());
}

fn redb_workspace() -> TempDir {
    let workspace = tempfile::tempdir().expect("tempdir");
    fs::write(workspace.path().join(".kg.toml"), "backend = \"redb\"\n").expect("write config");
    create_graph(workspace.path(), "redbgraph");
    add_node(workspace.path(), "redbgraph", "concept:alpha", "Alpha");
    workspace
}

#[test]
fn redb_pre_commit_fault_keeps_the_previous_graph() {
    let workspace = redb_workspace();
    let cwd = workspace.path();
    let before = run_ok(cwd, &["graph", "redbgraph", "stats"], &[]);

    let failed = run_with(
        cwd,
        &[
            "graph",
            "redbgraph",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[("KG_FAULT_INJECT", "pre_commit")],
    );
    assert!(!failed.status.success(), "pre-commit fault must fail");
    let after = run_ok(cwd, &["graph", "redbgraph", "stats"], &[]);
    assert_eq!(before, after, "graph contents must not change");
}

#[test]
fn malformed_schema_keeps_the_redb_database_unchanged() {
    let workspace = redb_workspace();
    let cwd = workspace.path();
    let before = run_ok(cwd, &["graph", "redbgraph", "stats"], &[]);
    fs::write(cwd.join(".kg.schema.toml"), "[node_types\nallowed =").expect("write schema");

    let failed = run_with(
        cwd,
        &[
            "graph",
            "redbgraph",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[],
    );
    assert!(
        !failed.status.success(),
        "malformed schema must fail the write"
    );
    let after = run_ok(cwd, &["graph", "redbgraph", "stats"], &[]);
    assert_eq!(before, after, "database contents must not change");
}

#[test]
fn redb_index_failure_after_commit_keeps_the_graph_and_reads_current_data() {
    let workspace = redb_workspace();
    let cwd = workspace.path();

    let output = run_with(
        cwd,
        &[
            "graph",
            "redbgraph",
            "node",
            "add",
            "concept:beta",
            "--type",
            "Concept",
            "--name",
            "Beta",
        ],
        &[("KG_FAULT_INJECT", "index_write")],
    );
    assert!(output.status.success(), "committed write must succeed");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("search index was not updated"),
        "expected an index warning: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let found = run_ok(
        cwd,
        &[
            "graph",
            "redbgraph",
            "node",
            "find",
            "beta",
            "--mode",
            "bm25",
        ],
        &[],
    );
    assert!(
        found.contains("concept:beta"),
        "reads must use current graph data: {found}"
    );
}

#[test]
fn stale_and_corrupt_bm25_indexes_are_ignored() {
    let workspace = redb_workspace();
    let cwd = workspace.path();
    let index = cache_path(cwd, "redbgraph.db.index.db");
    let fresh_index = bytes(&index);

    add_node(cwd, "redbgraph", "concept:beta", "Beta");
    fs::write(&index, &fresh_index).expect("restore stale index");

    let found = run_ok(
        cwd,
        &[
            "graph",
            "redbgraph",
            "node",
            "find",
            "beta",
            "--mode",
            "bm25",
        ],
        &[],
    );
    assert!(found.contains("concept:beta"), "stale index used: {found}");

    fs::write(&index, b"not a redb database").expect("corrupt index");
    let found = run_ok(
        cwd,
        &[
            "graph",
            "redbgraph",
            "node",
            "find",
            "beta",
            "--mode",
            "bm25",
        ],
        &[],
    );
    assert!(
        found.contains("concept:beta"),
        "corrupt index used: {found}"
    );

    fs::remove_file(&index).expect("remove index");
    let found = run_ok(
        cwd,
        &[
            "graph",
            "redbgraph",
            "node",
            "find",
            "beta",
            "--mode",
            "bm25",
        ],
        &[],
    );
    assert!(found.contains("concept:beta"), "missing index broke search");
}
