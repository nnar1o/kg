//! Deterministic release quality gate.
//!
//! The gate runs the production `kg baseline` command against the fixed
//! retrieval fixture and rejects a missing, empty, all-negative or changed
//! result. It is part of the normal `cargo test` run, so a release cannot pass
//! while the quality fixture is absent or no longer evaluates positive cases.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

const QUALITY_FIXTURE: &str = "quality-graph.json";
const GOLDEN_FIXTURE: &str = "golden.json";

/// Minimum number of fixed queries the golden set must contain.
const MIN_GOLDEN_CASES: u64 = 3;
/// Minimum number of positive expectations that must be retrieved.
const MIN_POSITIVE_HITS: u64 = 3;

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("agent-workflows")
        .join(name)
}

fn workspace_with_quality_graph() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    let graphs = dir.path().join(".kg").join("graphs");
    fs::create_dir_all(&graphs).expect("graph root");
    fs::copy(
        fixture_path(QUALITY_FIXTURE),
        graphs.join("gate-quality.json"),
    )
    .expect("copy quality fixture");
    dir
}

fn run_baseline(cwd: &Path, golden: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_kg"))
        .current_dir(cwd)
        .env("HOME", cwd)
        .env("USERPROFILE", cwd)
        .args([
            "graph",
            "gate-quality",
            "baseline",
            "--mode",
            "fuzzy",
            "--find-limit",
            "5",
            "--golden",
            golden.to_str().expect("utf8 path"),
            "--json",
        ])
        .output()
        .expect("run kg baseline")
}

#[derive(Debug)]
struct GateMetrics {
    cases: u64,
    hits: u64,
    top1: u64,
    hit_rate: f64,
    top1_rate: f64,
    mrr: f64,
    ndcg: f64,
}

fn metrics(report: &Value) -> GateMetrics {
    let golden = &report["golden"];
    GateMetrics {
        cases: golden["cases"].as_u64().unwrap_or(0),
        hits: golden["hits_any"].as_u64().unwrap_or(0),
        top1: golden["top1_hits"].as_u64().unwrap_or(0),
        hit_rate: golden["hit_rate"].as_f64().unwrap_or(0.0),
        top1_rate: golden["top1_rate"].as_f64().unwrap_or(0.0),
        mrr: golden["mrr"].as_f64().unwrap_or(0.0),
        ndcg: golden["ndcg_at_k"].as_f64().unwrap_or(0.0),
    }
}

/// Evaluate the release thresholds. `Err` is a gate failure, never a warning.
fn evaluate(report: &Value) -> Result<GateMetrics, String> {
    let metrics = metrics(report);
    if metrics.cases == 0 {
        return Err("golden set evaluated zero cases (empty evaluation)".to_owned());
    }
    if metrics.cases < MIN_GOLDEN_CASES {
        return Err(format!(
            "golden set has {} cases, minimum is {MIN_GOLDEN_CASES}",
            metrics.cases
        ));
    }
    if metrics.hits < MIN_POSITIVE_HITS {
        return Err(format!(
            "golden set evaluated {} positive hits, minimum is {MIN_POSITIVE_HITS}",
            metrics.hits
        ));
    }
    let mismatches = [
        ("hit_rate", metrics.hit_rate, 1.0),
        ("top1_rate", metrics.top1_rate, 1.0),
        ("mrr", metrics.mrr, 1.0),
        ("ndcg_at_k", metrics.ndcg, 1.0),
    ];
    for (name, actual, expected) in mismatches {
        if (actual - expected).abs() > f64::EPSILON {
            return Err(format!("{name} is {actual}, expected {expected}"));
        }
    }
    if metrics.top1 != metrics.hits {
        return Err(format!(
            "top1 hits {} do not match positive hits {}",
            metrics.top1, metrics.hits
        ));
    }
    Ok(metrics)
}

fn parse_report(stdout: &[u8]) -> Value {
    serde_json::from_slice(stdout).expect("baseline JSON report")
}

#[test]
fn golden_fixture_meets_release_thresholds_and_expected_graph_state() {
    let gold = fixture_path(GOLDEN_FIXTURE);
    assert!(
        gold.is_file(),
        "required golden fixture is missing: {}",
        gold.display()
    );
    let dir = workspace_with_quality_graph();
    let output = run_baseline(dir.path(), &gold);
    assert!(
        output.status.success(),
        "baseline failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = parse_report(&output.stdout);

    let metrics =
        evaluate(&report).unwrap_or_else(|failure| panic!("quality gate failed: {failure}"));
    assert_eq!(metrics.cases, 3);
    assert_eq!(metrics.hits, 3);
    assert_eq!(metrics.top1, 3);
    assert_eq!(report["quality"]["total_nodes"], 4);
    assert_eq!(report["quality"]["missing_descriptions"], 2);
    assert_eq!(report["quality"]["missing_facts"], 2);
}

#[test]
fn quality_gate_rejects_missing_fixture() {
    let dir = workspace_with_quality_graph();
    let missing = dir.path().join("does-not-exist.json");
    let output = run_baseline(dir.path(), &missing);
    assert!(!output.status.success(), "missing fixture was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("failed to read golden set"),
        "unexpected failure: {stderr}"
    );
}

#[test]
fn quality_gate_rejects_empty_and_all_negative_fixtures() {
    let dir = workspace_with_quality_graph();

    let empty = dir.path().join("empty-golden.json");
    fs::write(&empty, "[]").expect("write empty golden");
    let output = run_baseline(dir.path(), &empty);
    assert!(
        output.status.success(),
        "baseline itself should report zero cases"
    );
    let report = parse_report(&output.stdout);
    let failure = evaluate(&report).expect_err("empty golden set passed the gate");
    assert!(failure.contains("zero cases"), "{failure}");

    let negative = dir.path().join("negative-golden.json");
    fs::write(
        &negative,
        r#"[
  {"query":"lodowka","expected":["concept:not_present"]},
  {"query":"defrost","expected":["process:not_present"]},
  {"query":"freezer","expected":["concept:also_not_present"]}
]"#,
    )
    .expect("write negative golden");
    let output = run_baseline(dir.path(), &negative);
    assert!(output.status.success());
    let report = parse_report(&output.stdout);
    let failure = evaluate(&report).expect_err("all-negative golden set passed the gate");
    assert!(failure.contains("positive hits"), "{failure}");
}

/// The CI benchmark step must propagate a failing benchmark through the pipe
/// to `tee`. Without `set -euo pipefail` the pipeline exit status is tee's
/// (success), so a broken benchmark would stay green. This test runs the
/// exact shell construct the workflow uses, with a mock producer instead of
/// `cargo bench`, and fails if a nonzero producer stops propagating.
#[cfg(unix)]
#[test]
fn benchmark_pipe_propagates_failure_under_pipefail() {
    let dir = TempDir::new().expect("temp dir");
    let mock = dir.path().join("mock-bench.sh");
    fs::write(
        &mock,
        "#!/usr/bin/env bash\necho mock-benchmark-output\nexit 3\n",
    )
    .expect("write mock benchmark");
    Command::new("chmod")
        .arg("+x")
        .arg(&mock)
        .status()
        .expect("chmod mock benchmark");

    let run = |script: &str| {
        Command::new("bash")
            .arg("-c")
            .arg(script)
            .current_dir(dir.path())
            .output()
            .expect("run mock pipeline")
    };

    let guarded = run("set -euo pipefail; ./mock-bench.sh 2>&1 | tee bench.log");
    assert!(
        !guarded.status.success(),
        "pipefail pipeline masked a failing benchmark: {}",
        String::from_utf8_lossy(&guarded.stderr)
    );
    let log = fs::read_to_string(dir.path().join("bench.log")).expect("tee log");
    assert!(
        log.contains("mock-benchmark-output"),
        "log lost output: {log}"
    );

    // Contrast: the same pipeline without pipefail reports tee's success,
    // which is exactly the silent-green failure the workflow must avoid.
    let unguarded = run("./mock-bench.sh 2>&1 | tee bench-unguarded.log");
    assert!(
        unguarded.status.success(),
        "pipeline without pipefail should mask the failure (documented hazard)"
    );
}

/// Pin the textual contract of `.github/workflows/ci.yml`: every cargo
/// invocation is locked, the benchmark step runs under bash with pipefail,
/// and no job may opt out of failure with `continue-on-error`.
#[test]
fn ci_workflow_keeps_locked_commands_and_pipefail() {
    let ci_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".github")
        .join("workflows")
        .join("ci.yml");
    let ci = fs::read_to_string(&ci_path)
        .unwrap_or_else(|err| panic!("read {}: {err}", ci_path.display()));

    for required in [
        "cargo test --locked",
        "cargo clippy --locked --all-targets -- -D warnings",
        "cargo bench --locked --no-run",
        "cargo bench --locked --bench large_graph -- --quick 2>&1 | tee benchmark-results.txt",
        "set -euo pipefail",
        "shell: bash",
        "fail-fast: false",
    ] {
        assert!(
            ci.contains(required),
            "ci.yml lost required gate: {required}"
        );
    }
    assert!(
        !ci.contains("continue-on-error"),
        "ci.yml must not mask job failures"
    );
}
