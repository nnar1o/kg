mod common;

use std::path::{Path, PathBuf};

use common::{exec_ok, temp_workspace, test_graph_root};
use serde_json::Value;

const FIXTURE_GRAPH: &str = include_str!("fixtures/retrieval/graph.json");
const GOLDEN_BM25: &str = include_str!("fixtures/retrieval/golden-bm25.json");
const GOLDEN_FUZZY: &str = include_str!("fixtures/retrieval/golden-fuzzy.json");

/// Copy the fixed-identity fixture graph into a temporary graph root.
fn write_fixture_graph(cwd: &Path) {
    let root = test_graph_root(cwd);
    std::fs::create_dir_all(&root).expect("create graph root");
    std::fs::write(root.join("retrieval-golden.json"), FIXTURE_GRAPH).expect("write fixture graph");
}

fn write_golden(cwd: &Path, name: &str, body: &str) -> PathBuf {
    let path = cwd.join(name);
    std::fs::write(&path, body).expect("write golden set");
    path
}

fn baseline_json(cwd: &Path, golden: &Path, mode: &str, find_limit: &str, extra: &[&str]) -> Value {
    let mut args = vec![
        "kg",
        "retrieval-golden",
        "baseline",
        "--golden",
        golden.to_str().expect("golden path"),
        "--mode",
        mode,
        "--find-limit",
        find_limit,
        "--json",
    ];
    args.extend_from_slice(extra);
    let output = exec_ok(&args, cwd);
    serde_json::from_str(&output).expect("baseline json")
}

#[test]
fn baseline_evaluates_fixed_fixture_without_quality_loss() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());
    let golden = write_golden(dir.path(), "golden-bm25.json", GOLDEN_BM25);

    let report = baseline_json(dir.path(), &golden, "bm25", "5", &[]);
    let golden = &report["golden"];

    assert_eq!(golden["fixture_version"], "retrieval-golden/v1");
    assert_eq!(golden["mode"], "bm25");
    assert_eq!(golden["k"], 5);
    assert_eq!(golden["evaluated"], true);
    assert_eq!(golden["cases"], 9);
    assert_eq!(golden["no_match_cases"], 3);
    assert_eq!(golden["false_positives"], 0);
    assert_eq!(golden["duplicate_returns"], 0);
    assert_eq!(golden["hit_rate"], 1.0);
    assert_eq!(golden["top1_rate"], 1.0);
    assert_eq!(golden["mrr"], 1.0);
    assert_eq!(golden["ndcg_at_k"], 1.0);
}

#[test]
fn baseline_fuzzy_fixture_reports_no_false_positives() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());
    let golden = write_golden(dir.path(), "golden-fuzzy.json", GOLDEN_FUZZY);

    let report = baseline_json(dir.path(), &golden, "fuzzy", "5", &[]);
    let golden = &report["golden"];

    assert_eq!(golden["mode"], "fuzzy");
    assert_eq!(golden["cases"], 11);
    assert_eq!(golden["no_match_cases"], 2);
    assert_eq!(golden["false_positives"], 0);
    assert_eq!(golden["ndcg_at_k"], 1.0);
}

#[test]
fn incomplete_retrieval_uses_ideal_relevant_count() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());
    let golden = write_golden(
        dir.path(),
        "golden-incomplete.json",
        r#"{
            "fixture_version": "retrieval-incomplete/v1",
            "graph": "retrieval-golden",
            "mode": "bm25",
            "k": 3,
            "cases": [
                {
                    "id": "only_one_of_two_returned",
                    "query": "OAuth2 producenta",
                    "expected": ["interface:smart_api", "concept:compressor"]
                }
            ],
            "no_match": []
        }"#,
    );

    let report = baseline_json(dir.path(), &golden, "bm25", "3", &[]);
    let ndcg = report["golden"]["ndcg_at_k"].as_f64().expect("ndcg");
    let expected = 1.0 / (1.0 + 1.0 / 3.0f64.log2());

    assert!(
        (ndcg - expected).abs() < 1e-9,
        "nDCG {ndcg} should be {expected}"
    );
}

#[test]
fn no_match_checks_report_false_positives() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());
    let golden = write_golden(
        dir.path(),
        "golden-false-positive.json",
        r#"{
            "fixture_version": "retrieval-false-positive/v1",
            "graph": "retrieval-golden",
            "mode": "bm25",
            "k": 3,
            "cases": [
                {"id": "exact", "query": "lodowka", "expected": ["concept:refrigerator"]}
            ],
            "no_match": [
                {"id": "known_hit_is_flagged", "query": "lodowka"},
                {"id": "truly_unmatched", "query": "kryptowaluta blockchain"}
            ]
        }"#,
    );

    let report = baseline_json(dir.path(), &golden, "bm25", "3", &[]);
    let golden = &report["golden"];

    assert_eq!(golden["no_match_cases"], 2);
    assert_eq!(golden["false_positives"], 1);
    assert_eq!(golden["false_positive_rate"], 0.5);
}

#[test]
fn golden_fixture_metadata_must_match_the_run() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());
    let golden = write_golden(
        dir.path(),
        "golden-mismatch.json",
        r#"{
            "fixture_version": "retrieval-mismatch/v1",
            "graph": "retrieval-golden",
            "mode": "fuzzy",
            "k": 3,
            "cases": [{"id": "exact", "query": "lodowka", "expected": ["concept:refrigerator"]}]
        }"#,
    );

    let output = std::process::Command::new(assert_cmd::cargo::cargo_bin("kg"))
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .args([
            "retrieval-golden",
            "baseline",
            "--golden",
            golden.to_str().expect("golden path"),
            "--mode",
            "bm25",
            "--find-limit",
            "3",
        ])
        .output()
        .expect("run kg");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("golden set records mode `fuzzy`"),
        "stderr was: {stderr}"
    );
}

#[test]
fn empty_case_set_is_reported_as_no_evaluation() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());
    let golden = write_golden(
        dir.path(),
        "golden-empty.json",
        r#"{
            "fixture_version": "retrieval-empty/v1",
            "graph": "retrieval-golden",
            "mode": "bm25",
            "k": 3,
            "cases": [],
            "no_match": [{"id": "unrelated", "query": "kryptowaluta blockchain"}]
        }"#,
    );

    let report = baseline_json(dir.path(), &golden, "bm25", "3", &[]);
    let golden = &report["golden"];

    assert_eq!(golden["evaluated"], false);
    assert_eq!(golden["cases"], 0);
    assert_eq!(golden["no_match_cases"], 1);
    assert_eq!(golden["false_positives"], 0);
}

#[test]
fn include_features_flag_adds_feature_nodes_to_evaluation() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());
    let golden = write_golden(
        dir.path(),
        "golden-features.json",
        include_str!("fixtures/retrieval/golden-features.json"),
    );

    let excluded = baseline_json(dir.path(), &golden, "bm25", "5", &[]);
    assert_eq!(excluded["golden"]["hit_rate"], 0.0);

    let included = baseline_json(dir.path(), &golden, "bm25", "5", &["--include-features"]);
    assert_eq!(included["golden"]["hit_rate"], 1.0);
    assert_eq!(included["golden"]["top1_rate"], 1.0);
}

fn write_redb_fixture(cwd: &Path) {
    common::write_config(cwd, "backend = \"redb\"\n");
    exec_ok(&["kg", "create", "retrieval-golden"], cwd);
    let fixture = cwd.join("fixture-graph.json");
    std::fs::write(&fixture, FIXTURE_GRAPH).expect("write fixture graph");
    exec_ok(
        &[
            "kg",
            "retrieval-golden",
            "import-json",
            "--input",
            fixture.to_str().expect("fixture path"),
        ],
        cwd,
    );
}

fn index_path(cwd: &Path) -> PathBuf {
    cwd.join(".kg")
        .join("cache")
        .join("retrieval-golden.db.index.db")
}

fn find_json(cwd: &Path, mode: &str) -> String {
    exec_ok(
        &[
            "kg",
            "retrieval-golden",
            "node",
            "find",
            "smart api",
            "drzwi",
            "drzwi otwarcie",
            "--mode",
            mode,
            "--json",
        ],
        cwd,
    )
}

#[test]
fn indexed_and_uncached_find_return_identical_results() {
    let dir = temp_workspace();
    write_redb_fixture(dir.path());
    assert!(index_path(dir.path()).exists(), "import publishes an index");

    let warm = find_json(dir.path(), "bm25");
    std::fs::remove_file(index_path(dir.path())).expect("drop index");
    let cold = find_json(dir.path(), "bm25");

    assert_eq!(warm, cold, "cached and uncached BM25 results must match");
}

#[test]
fn find_results_are_stable_across_processes() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());

    let first = find_json(dir.path(), "bm25");
    let second = find_json(dir.path(), "bm25");

    assert_eq!(first, second);
}

#[test]
fn unchanged_indexed_content_reuses_the_index() {
    let dir = temp_workspace();
    write_redb_fixture(dir.path());
    let before = std::fs::read(index_path(dir.path())).expect("index");

    exec_ok(
        &[
            "kg",
            "retrieval-golden",
            "node",
            "modify",
            "convention:commit_style",
            "--importance",
            "0.8",
        ],
        dir.path(),
    );
    let reused = std::fs::read(index_path(dir.path())).expect("index");
    assert_eq!(
        before, reused,
        "importance does not feed the index, so it must be reused"
    );

    exec_ok(
        &[
            "kg",
            "retrieval-golden",
            "node",
            "modify",
            "convention:commit_style",
            "--description",
            "Konwencja opisow commitow repozytorium z prefiksem",
        ],
        dir.path(),
    );
    let rebuilt = std::fs::read(index_path(dir.path())).expect("index");
    assert_ne!(
        before, rebuilt,
        "changed index content must rebuild the index"
    );
}

#[test]
fn multi_query_find_logs_one_count_per_query_matching_json() {
    let dir = temp_workspace();
    write_fixture_graph(dir.path());

    let output = exec_ok(
        &[
            "kg",
            "retrieval-golden",
            "node",
            "find",
            "smart api",
            "kryptowaluta blockchain",
            "--mode",
            "bm25",
            "--json",
        ],
        dir.path(),
    );
    let report: Value = serde_json::from_str(&output).expect("find json");
    let rendered: Vec<usize> = report["queries"]
        .as_array()
        .expect("queries")
        .iter()
        .map(|query| query["nodes"].as_array().expect("nodes").len())
        .collect();

    let log = std::fs::read_dir(dir.path().join(".kg").join("cache"))
        .expect("cache dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".access.log"))
        })
        .expect("access log");
    let logged: Vec<usize> = std::fs::read_to_string(log)
        .expect("read log")
        .lines()
        .filter(|line| line.contains("\tFIND\t"))
        .map(|line| {
            line.split('\t')
                .nth(3)
                .and_then(|value| value.parse().ok())
                .expect("result count")
        })
        .collect();

    assert_eq!(logged, rendered, "logged and rendered counts must agree");
}
