mod common;

use common::{exec_ok, temp_workspace, test_graph_root, write_fixture};

#[test]
fn baseline_reports_quality_cost_and_golden_metrics_without_feedback() {
    let dir = temp_workspace();
    let graph_root = test_graph_root(dir.path());
    write_fixture(&graph_root);

    // A historical feedback log must not contribute to current metrics.
    let feedback_log = dir
        .path()
        .join(".kg")
        .join("cache")
        .join("kg-mcp.feedback.log");
    std::fs::create_dir_all(feedback_log.parent().expect("feedback parent"))
        .expect("create feedback cache dir");
    std::fs::write(
        &feedback_log,
        "ts_ms=1\tuid=aaaaaa\taction=YES\tpick=-\tselected=concept:refrigerator\tgraph=fridge\tqueries=lodowka\n\
ts_ms=2\tuid=bbbbbb\taction=NO\tpick=-\tselected=-\tgraph=fridge\tqueries=unknown\n",
    )
    .expect("write feedback log");

    let access_log = dir
        .path()
        .join(".kg")
        .join("cache")
        .join("fridge.json.access.log");
    std::fs::write(
        &access_log,
        "2026-04-01 10:00:00.000\tFIND\tlodowka\t1\t10ms\n\
2026-04-01 10:00:01.000\tFIND\tunknown\t0\t10ms\n\
2026-04-01 10:00:02.000\tGET\tconcept:refrigerator\t1\t2ms\n",
    )
    .expect("write access log");

    let golden_path = dir.path().join("golden.json");
    std::fs::write(
        &golden_path,
        r#"[
  {"query": "lodowka", "expected": ["concept:refrigerator"]},
  {"query": "unknown thing", "expected": ["concept:not_found"]}
]"#,
    )
    .expect("write golden set");

    let output = exec_ok(
        &[
            "kg",
            "fridge",
            "baseline",
            "--golden",
            golden_path.to_str().expect("golden path"),
        ],
        dir.path(),
    );

    assert!(output.contains("= baseline"));
    assert!(output.contains("quality_score_0_100:"));
    assert!(!output.contains("feedback"));
    assert!(output.contains("cost:"));
    assert!(output.contains("- find_operations: 2"));
    assert!(output.contains("- token_cost:"));
    assert!(output.contains("golden_set:"));
    assert!(output.contains("cases: 2"));
    assert!(output.contains("ndcg@k:"));
}

#[test]
fn baseline_json_has_no_feedback_fields() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));

    let output = exec_ok(&["kg", "fridge", "baseline", "--json"], dir.path());
    let parsed: serde_json::Value = serde_json::from_str(&output).expect("baseline json");
    let text = parsed.to_string().to_ascii_lowercase();
    assert!(!text.contains("feedback"));
    assert!(parsed["cost"]["find_operations"].is_number());
    assert!(parsed["quality_score"]["score_0_100"].is_number());
}
