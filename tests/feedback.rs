mod common;

use assert_cmd::cargo::cargo_bin;
use common::{exec_ok, temp_workspace, test_graph_root};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn exec_fail(args: &[&str], cwd: &Path) -> (String, String) {
    let output = Command::new(cargo_bin("kg"))
        .current_dir(cwd)
        .env("HOME", cwd)
        .args(args.iter().skip(1))
        .output()
        .expect("run kg");
    assert!(
        !output.status.success(),
        "command unexpectedly succeeded: {args:?}"
    );
    (
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

fn create_graph_with_nodes(cwd: &Path) {
    exec_ok(&["kg", "create", "fridge"], cwd);
    for (id, name, importance) in [
        ("concept:compressor", "Compressor Control", "0.9"),
        ("process:defrost", "Auto Defrost", "0.3"),
    ] {
        exec_ok(
            &[
                "kg",
                "fridge",
                "node",
                "add",
                id,
                "--type",
                if id.starts_with("concept:") {
                    "Concept"
                } else {
                    "Process"
                },
                "--name",
                name,
                "--description",
                "deterministic ranking fixture",
                "--domain-area",
                "cooling",
                "--provenance",
                "U",
                "--confidence",
                "0.9",
                "--importance",
                importance,
                "--created-at",
                "2026-01-01T00:00:00Z",
                "--source",
                "DOC fixtures/fridge.md",
                "--fact",
                name,
            ],
            cwd,
        );
    }
}

fn graph_bytes(cwd: &Path) -> Vec<u8> {
    fs::read(test_graph_root(cwd).join("fridge.kg")).expect("read graph bytes")
}

fn find_output(cwd: &Path) -> String {
    exec_ok(
        &[
            "kg",
            "fridge",
            "node",
            "find",
            "compressor",
            "--mode",
            "fuzzy",
            "--debug-score",
        ],
        cwd,
    )
}

#[test]
fn feedback_commands_and_flags_are_removed_without_graph_changes() {
    let dir = temp_workspace();
    create_graph_with_nodes(dir.path());
    let before = graph_bytes(dir.path());

    for args in [
        vec!["kg", "feedback-log"],
        vec!["kg", "fridge", "feedback-summary"],
        vec![
            "kg",
            "fridge",
            "node",
            "find",
            "compressor",
            "--skip-feedback",
        ],
        vec![
            "kg",
            "fridge",
            "node",
            "find",
            "compressor",
            "--with-feedback",
        ],
    ] {
        let (stdout, stderr) = exec_fail(&args, dir.path());
        assert!(
            stdout.to_ascii_lowercase().contains("error")
                || stderr.to_ascii_lowercase().contains("error")
                || stderr.contains("unrecognized")
                || stderr.contains("unexpected argument"),
            "expected a clear failure for {args:?}, got stdout={stdout} stderr={stderr}"
        );
        assert_eq!(
            graph_bytes(dir.path()),
            before,
            "{args:?} changed the graph"
        );
    }
}

#[test]
fn historical_feedback_metadata_and_log_do_not_change_ranking() {
    let baseline_dir = temp_workspace();
    create_graph_with_nodes(baseline_dir.path());
    let baseline_output = find_output(baseline_dir.path());

    let legacy_dir = temp_workspace();
    create_graph_with_nodes(legacy_dir.path());
    let graph_path = test_graph_root(legacy_dir.path()).join("fridge.kg");
    let raw = fs::read_to_string(&graph_path).expect("read kg");
    let mut injected = String::new();
    for line in raw.lines() {
        injected.push_str(line);
        injected.push('\n');
        if line == "V 0.9" {
            injected.push_str("- feedback_score 9\n");
            injected.push_str("- feedback_count 3\n");
            injected.push_str("- feedback_last_ts_ms 123\n");
        }
    }
    assert!(injected.contains("- feedback_score 9"));
    fs::write(&graph_path, injected).expect("write legacy kg");

    let cache = legacy_dir.path().join(".kg").join("cache");
    fs::create_dir_all(&cache).expect("cache dir");
    fs::write(
        cache.join("fridge.kglog"),
        "2026-01-01 00:00:00.000 tester01 F concept:compressor YES\n",
    )
    .expect("write F record");

    assert_eq!(
        find_output(legacy_dir.path()),
        baseline_output,
        "retired feedback metadata or F log entries must not affect ranking"
    );
}

#[test]
fn repeated_find_and_get_leave_graph_bytes_unchanged() {
    let dir = temp_workspace();
    create_graph_with_nodes(dir.path());
    let before = graph_bytes(dir.path());
    let first = find_output(dir.path());
    exec_ok(
        &["kg", "fridge", "node", "get", "concept:compressor"],
        dir.path(),
    );
    let second = find_output(dir.path());
    assert_eq!(first, second);
    assert_eq!(graph_bytes(dir.path()), before);
}

#[test]
fn export_omits_retired_feedback_fields() {
    let dir = temp_workspace();
    create_graph_with_nodes(dir.path());

    let export_path: PathBuf = dir.path().join("export.json");
    exec_ok(
        &[
            "kg",
            "fridge",
            "export-json",
            "--output",
            export_path.to_str().expect("path"),
        ],
        dir.path(),
    );
    let raw = fs::read_to_string(export_path).expect("read export");
    let lower = raw.to_ascii_lowercase();
    assert!(!lower.contains("feedback"));
    assert!(!lower.contains("\"scan\""));
}
