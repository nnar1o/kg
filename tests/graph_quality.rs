mod common;

use common::{exec_ok, load_graph, temp_workspace, test_graph_root, write_fixture, write_graph};
use kg::{Edge, Node, NodeProperties};

#[test]
fn graph_stats_reports_counts() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));
    let output = exec_ok(
        &[
            "kg",
            "graph",
            "fridge",
            "stats",
            "--by-type",
            "--by-relation",
            "--show-sources",
        ],
        dir.path(),
    );
    assert!(output.contains("= stats"));
    assert!(output.contains("nodes:"));
    assert!(output.contains("types:"));
    assert!(output.contains("relations:"));
    assert!(output.contains("sources:"));
}

#[test]
fn graph_missing_descriptions_alias_works() {
    let dir = temp_workspace();
    let path = write_fixture(&test_graph_root(dir.path()));
    let mut graph = load_graph(&path);
    graph
        .node_by_id_mut("concept:temperature")
        .expect("node")
        .properties
        .description
        .clear();
    write_graph(&path, &graph);
    let output = exec_ok(
        &[
            "kg",
            "graph",
            "fridge",
            "missing-descriptions",
            "--limit",
            "10",
        ],
        dir.path(),
    );
    assert!(output.contains("= missing-descriptions ("));
    assert!(output.contains("concept:temperature"));
}

#[test]
fn graph_missing_facts_quality_command_works() {
    let dir = temp_workspace();
    let path = write_fixture(&test_graph_root(dir.path()));
    let mut graph = load_graph(&path);
    graph
        .node_by_id_mut("process:defrost")
        .expect("node")
        .properties
        .key_facts
        .clear();
    write_graph(&path, &graph);
    let output = exec_ok(
        &[
            "kg",
            "graph",
            "fridge",
            "quality",
            "missing-facts",
            "--limit",
            "10",
        ],
        dir.path(),
    );
    assert!(output.contains("= missing-facts ("));
    assert!(output.contains("process:defrost"));
}

#[test]
fn graph_duplicates_detects_similar_names() {
    let dir = temp_workspace();
    let path = write_fixture(&test_graph_root(dir.path()));
    let mut graph = load_graph(&path);
    graph.nodes.push(Node {
        id: "concept:smart_home_api".to_owned(),
        r#type: "Interface".to_owned(),
        name: "Smart Home API".to_owned(),
        properties: NodeProperties::default(),
        source_files: vec!["smart_home_integration.md".to_owned()],
    });
    graph.refresh_counts();
    write_graph(&path, &graph);
    let output = exec_ok(
        &[
            "kg",
            "graph",
            "fridge",
            "quality",
            "duplicates",
            "--threshold",
            "0.7",
        ],
        dir.path(),
    );
    assert!(output.contains("= duplicates ("));
    assert!(output.contains("interface:smart_api"));
    assert!(output.contains("concept:smart_home_api"));
}

#[test]
fn graph_edge_gaps_reports_structural_gaps() {
    let dir = temp_workspace();
    let path = write_fixture(&test_graph_root(dir.path()));
    let mut graph = load_graph(&path);
    graph.nodes.push(Node {
        id: "datastore:manual_cache".to_owned(),
        r#type: "DataStore".to_owned(),
        name: "Manual Cache".to_owned(),
        properties: NodeProperties::default(),
        source_files: vec!["manual.md".to_owned()],
    });
    graph.nodes.push(Node {
        id: "process:manual_sync".to_owned(),
        r#type: "Process".to_owned(),
        name: "Manual Sync".to_owned(),
        properties: NodeProperties::default(),
        source_files: vec!["manual.md".to_owned()],
    });
    graph.refresh_counts();
    write_graph(&path, &graph);
    let output = exec_ok(&["kg", "graph", "fridge", "edge-gaps"], dir.path());
    assert!(output.contains("datastore-missing-stored-in:"));
    assert!(output.contains("datastore:manual_cache"));
    assert!(output.contains("process:manual_sync"));
}

#[test]
fn graph_audit_reports_invalid_conditions() {
    let dir = temp_workspace();
    let path = write_fixture(&test_graph_root(dir.path()));
    let mut graph = load_graph(&path);
    graph.nodes.push(Node {
        id: "concept:refrigerator".to_owned(),
        r#type: "Concept".to_owned(),
        name: "Duplicate Refrigerator".to_owned(),
        properties: NodeProperties::default(),
        source_files: vec!["missing.md".to_owned()],
    });
    graph.refresh_counts();
    write_graph(&path, &graph);
    let output = exec_ok(
        &["kg", "graph", "fridge", "audit", "--deep", "--limit", "20"],
        dir.path(),
    );
    assert!(output.contains("= audit"));
    assert!(output.contains("status: INVALID"));
    assert!(output.contains("duplicate node id: concept:refrigerator"));
    assert!(output.contains("missing source file:"));
}

#[test]
fn graph_check_reports_validation_errors() {
    let dir = temp_workspace();
    let path = write_fixture(&test_graph_root(dir.path()));
    let mut graph = load_graph(&path);
    graph.nodes.push(Node {
        id: "bad-id".to_owned(),
        r#type: "WeirdType".to_owned(),
        name: String::new(),
        properties: NodeProperties {
            confidence: Some(1.5),
            importance: 9.0,
            ..NodeProperties::default()
        },
        source_files: Vec::new(),
    });
    graph.refresh_counts();
    write_graph(&path, &graph);
    let output = exec_ok(
        &["kg", "graph", "fridge", "check", "--limit", "20"],
        dir.path(),
    );
    assert!(output.contains("= check"));
    assert!(output.contains("status: INVALID"));
    assert!(output.contains("node id bad-id does not match prefix:snake_case"));
    assert!(output.contains("node bad-id missing name"));
    assert!(output.contains("node bad-id missing source_files"));
    assert!(output.contains("importance out of range"));
}

#[test]
fn graph_check_reports_relation_semantic_type_mismatch() {
    let dir = temp_workspace();
    let path = write_fixture(&test_graph_root(dir.path()));
    let mut graph = load_graph(&path);
    graph.edges.push(Edge {
        source_id: "datastore:settings_storage".to_owned(),
        relation: "HAS".to_owned(),
        target_id: "process:cooling".to_owned(),
        properties: Default::default(),
    });
    graph.refresh_counts();
    write_graph(&path, &graph);

    let output = exec_ok(
        &["kg", "graph", "fridge", "check", "--limit", "50"],
        dir.path(),
    );
    assert!(output.contains("status: INVALID"));
    assert!(output.contains("DataStore cannot be source of HAS"));
    assert!(output.contains("Process cannot be target of HAS"));
    assert!(output.contains("datastore:settings_storage HAS process:cooling"));
}

// ---------------------------------------------------------------------------
// Knowledge review
// ---------------------------------------------------------------------------

use kg::{EdgeProperties, GraphFile};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

fn review_node(id: &str, node_type: &str, name: &str) -> Node {
    Node {
        id: id.to_owned(),
        r#type: node_type.to_owned(),
        name: name.to_owned(),
        properties: NodeProperties {
            description: format!("{name} description"),
            domain_area: "review".to_owned(),
            key_facts: vec![format!("{name} fact")],
            provenance: "U".to_owned(),
            confidence: Some(0.9),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
            ..NodeProperties::default()
        },
        source_files: vec!["DOC docs/review.md".to_owned()],
    }
}

fn review_edge(source: &str, relation: &str, target: &str) -> kg::Edge {
    kg::Edge {
        source_id: source.to_owned(),
        relation: relation.to_owned(),
        target_id: target.to_owned(),
        properties: EdgeProperties::default(),
    }
}

fn write_review_fixture(cwd: &Path, name: &str, graph: &mut GraphFile) -> std::path::PathBuf {
    graph.refresh_counts();
    let path = test_graph_root(cwd).join(format!("{name}.kg"));
    std::fs::create_dir_all(test_graph_root(cwd)).expect("create graph root");
    write_graph(&path, graph);
    path
}

fn review_json(cwd: &Path, graph: &str, extra: &[&str]) -> Value {
    let mut args = vec![
        "kg",
        "graph",
        graph,
        "quality",
        "review",
        "--as-of",
        "2026-05-01T00:00:00Z",
        "--json",
    ];
    if !extra.contains(&"--limit") {
        args.extend_from_slice(&["--limit", "200"]);
    }
    args.extend_from_slice(extra);
    let output = exec_ok(&args, cwd);
    serde_json::from_str(&output).expect("review json")
}

fn finding_codes(report: &Value) -> BTreeSet<String> {
    report["findings"]
        .as_array()
        .expect("findings array")
        .iter()
        .map(|finding| finding["code"].as_str().expect("code").to_owned())
        .collect()
}

fn build_all_codes_fixture(graph: &mut GraphFile) {
    graph
        .nodes
        .push(review_node("concept:clean", "Concept", "Clean Hub"));
    graph.nodes.push(review_node(
        "concept:dup_alpha",
        "Concept",
        "Temperature Sensor",
    ));
    graph.nodes.push(review_node(
        "concept:dup_beta",
        "Concept",
        "Temperature Sensor API",
    ));
    graph.nodes.push(review_node(
        "datastore:orphan_store",
        "DataStore",
        "Orphan Store",
    ));

    let mut missing_description = review_node("concept:missing_description", "Concept", "Alpha");
    missing_description.properties.description.clear();
    graph.nodes.push(missing_description);

    let mut missing_facts = review_node("concept:missing_facts", "Concept", "Beta");
    missing_facts.properties.key_facts.clear();
    graph.nodes.push(missing_facts);

    let mut missing_source = review_node("concept:missing_source", "Concept", "Gamma");
    missing_source.source_files.clear();
    graph.nodes.push(missing_source);

    let mut expired = review_node("concept:expired", "Concept", "Delta");
    expired.properties.valid_to = "2026-04-01".to_owned();
    graph.nodes.push(expired);

    let mut bad_range = review_node("concept:bad_range", "Concept", "Epsilon");
    bad_range.properties.valid_from = "2026-05-01".to_owned();
    bad_range.properties.valid_to = "2026-04-01".to_owned();
    graph.nodes.push(bad_range);

    let mut invalid_importance = review_node("concept:invalid_importance", "Concept", "Zeta");
    invalid_importance.properties.importance = 9.0;
    graph.nodes.push(invalid_importance);

    for target in [
        "concept:dup_alpha",
        "concept:dup_beta",
        "datastore:orphan_store",
        "concept:missing_description",
        "concept:missing_facts",
        "concept:missing_source",
        "concept:expired",
        "concept:bad_range",
        "concept:invalid_importance",
    ] {
        graph
            .edges
            .push(review_edge("concept:clean", "HAS", target));
    }
    graph
        .edges
        .push(review_edge("concept:clean", "HAS", "concept:dangling"));
}

#[test]
fn review_reports_every_finding_code() {
    let dir = temp_workspace();
    let mut graph = GraphFile::new("review_all");
    build_all_codes_fixture(&mut graph);
    write_review_fixture(dir.path(), "review_all", &mut graph);

    let report = review_json(dir.path(), "review_all", &[]);
    let codes = finding_codes(&report);

    for expected in [
        "INVALID_REFERENCE",
        "SCHEMA_VIOLATION",
        "INVALID_VALIDITY_RANGE",
        "EXPIRED_VALIDITY",
        "MISSING_DESCRIPTION",
        "MISSING_FACTS",
        "MISSING_SOURCE",
        "DUPLICATE_CANDIDATE",
        "EDGE_GAP",
    ] {
        assert!(
            codes.contains(expected),
            "missing {expected} in {codes:?}\n{report:#}"
        );
    }

    let findings = report["findings"].as_array().expect("findings");
    let mut counted = 0;
    for finding in findings {
        counted += 1;
        assert!(!finding["evidence"].as_array().expect("evidence").is_empty());
        assert!(!finding["question"].as_str().expect("question").is_empty());
        let severity = finding["severity"].as_str().expect("severity");
        let code = finding["code"].as_str().expect("code");
        let expected_severity = match code {
            "INVALID_REFERENCE" | "SCHEMA_VIOLATION" | "INVALID_VALIDITY_RANGE" => "error",
            "EXPIRED_VALIDITY" | "DUPLICATE_CANDIDATE" | "EDGE_GAP" => "warning",
            _ => "info",
        };
        assert_eq!(severity, expected_severity, "severity for {code}");
    }
    assert_eq!(
        report["total_findings"].as_u64().expect("total"),
        counted as u64
    );
}

#[test]
fn review_clean_graph_has_no_findings() {
    let dir = temp_workspace();
    let mut graph = GraphFile::new("review_clean");
    graph
        .nodes
        .push(review_node("concept:alpha", "Concept", "Alpha"));
    graph
        .nodes
        .push(review_node("concept:beta", "Concept", "Beta"));
    graph
        .edges
        .push(review_edge("concept:alpha", "HAS", "concept:beta"));
    write_review_fixture(dir.path(), "review_clean", &mut graph);

    let report = review_json(dir.path(), "review_clean", &[]);
    assert_eq!(report["total_findings"].as_u64(), Some(0), "{report:#}");
    assert_eq!(report["shown"].as_u64(), Some(0));
    assert_eq!(
        report["counts_by_code"].as_object().expect("counts").len(),
        0
    );
    assert!(report["findings"].as_array().expect("findings").is_empty());

    let text = exec_ok(
        &[
            "kg",
            "graph",
            "review_clean",
            "quality",
            "review",
            "--as-of",
            "2026-05-01T00:00:00Z",
        ],
        dir.path(),
    );
    assert!(text.contains("total: 0"));
    assert!(text.contains("shown: 0"));
}

#[test]
fn review_is_stable_and_limits_after_sorting() {
    let dir = temp_workspace();
    let mut graph = GraphFile::new("review_stable");
    build_all_codes_fixture(&mut graph);
    write_review_fixture(dir.path(), "review_stable", &mut graph);

    let args = [
        "kg",
        "graph",
        "review_stable",
        "quality",
        "review",
        "--as-of",
        "2026-05-01T00:00:00Z",
        "--limit",
        "3",
        "--json",
    ];
    let first = exec_ok(&args, dir.path());
    let second = exec_ok(&args, dir.path());
    assert_eq!(first, second, "review output is not stable");

    let report: Value = serde_json::from_str(&first).expect("review json");
    assert_eq!(report["shown"].as_u64(), Some(3));
    assert_eq!(report["findings"].as_array().expect("findings").len(), 3);
    assert!(
        report["total_findings"].as_u64().expect("total") > 3,
        "{report:#}"
    );
    assert_eq!(report["findings"][0]["severity"].as_str(), Some("error"));

    let single = review_json(dir.path(), "review_stable", &["--limit", "1"]);
    assert_eq!(single["shown"].as_u64(), Some(1));
    assert_eq!(single["findings"].as_array().expect("findings").len(), 1);
    assert_eq!(single["findings"][0], report["findings"][0]);
}

#[test]
fn review_does_not_change_graph_bytes() {
    let dir = temp_workspace();
    let mut graph = GraphFile::new("review_readonly");
    build_all_codes_fixture(&mut graph);
    let path = write_review_fixture(dir.path(), "review_readonly", &mut graph);

    let json_before = std::fs::read(&path).expect("read graph before");
    // Reads are non-destructive: no native side-by-side file appears.
    exec_ok(
        &[
            "kg",
            "graph",
            "review_readonly",
            "quality",
            "review",
            "--as-of",
            "2026-05-01T00:00:00Z",
        ],
        dir.path(),
    );
    let kg_path = path.with_extension("kg");
    let kg_before = std::fs::read(&kg_path).expect("read native graph");
    assert_eq!(json_before, kg_before, "review changed the graph before");
    exec_ok(
        &[
            "kg",
            "graph",
            "review_readonly",
            "quality",
            "review",
            "--as-of",
            "2026-05-01T00:00:00Z",
            "--json",
        ],
        dir.path(),
    );
    let json_after = std::fs::read(&path).expect("read graph after");
    let kg_after = std::fs::read(&kg_path).expect("read native graph after");
    assert_eq!(json_before, json_after, "review modified the JSON graph");
    assert_eq!(kg_before, kg_after, "review modified the native graph");
}

#[test]
fn review_does_not_scan_source_files_on_disk() {
    let dir = temp_workspace();
    let mut graph = GraphFile::new("review_sources");
    let mut alpha = review_node("concept:alpha", "Concept", "Alpha");
    alpha.source_files = vec!["DOC missing/does-not-exist.md".to_owned()];
    graph.nodes.push(alpha);
    let mut beta = review_node("concept:beta", "Concept", "Beta");
    beta.source_files = vec!["DOC missing/does-not-exist.md".to_owned()];
    graph.nodes.push(beta);
    graph
        .edges
        .push(review_edge("concept:alpha", "HAS", "concept:beta"));
    write_review_fixture(dir.path(), "review_sources", &mut graph);

    let report = review_json(dir.path(), "review_sources", &[]);
    assert_eq!(report["total_findings"].as_u64(), Some(0), "{report:#}");

    // A deep audit proves the source path is indeed missing; review must not care.
    let audit = exec_ok(
        &[
            "kg",
            "graph",
            "review_sources",
            "audit",
            "--deep",
            "--limit",
            "50",
        ],
        dir.path(),
    );
    assert!(audit.contains("missing source file:"));
}

#[test]
fn review_then_explicit_fix_removes_only_targeted_finding() {
    let dir = temp_workspace();
    let mut graph = GraphFile::new("review_fix");
    let mut fixme = review_node("concept:fixme", "Concept", "Fix Me");
    fixme.properties.description.clear();
    graph.nodes.push(fixme);
    let mut expired = review_node("concept:expired", "Concept", "Still Expired");
    expired.properties.valid_to = "2026-04-01".to_owned();
    graph.nodes.push(expired);
    graph
        .edges
        .push(review_edge("concept:fixme", "HAS", "concept:expired"));
    write_review_fixture(dir.path(), "review_fix", &mut graph);

    let before = review_json(dir.path(), "review_fix", &[]);
    assert!(finding_codes(&before).contains("MISSING_DESCRIPTION"));
    assert!(finding_codes(&before).contains("EXPIRED_VALIDITY"));

    exec_ok(
        &[
            "kg",
            "graph",
            "review_fix",
            "node",
            "modify",
            "concept:fixme",
            "--description",
            "Fix Me is the entry point",
        ],
        dir.path(),
    );

    let after = review_json(dir.path(), "review_fix", &[]);
    let codes = finding_codes(&after);
    assert!(!codes.contains("MISSING_DESCRIPTION"), "{after:#}");
    assert!(codes.contains("EXPIRED_VALIDITY"), "{after:#}");

    let expired = after["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|finding| finding["code"] == "EXPIRED_VALIDITY")
        .expect("expired finding");
    assert_eq!(
        expired["node_ids"].as_array().expect("node ids")[0],
        "concept:expired"
    );
    assert_eq!(
        after["total_findings"].as_u64(),
        Some(before["total_findings"].as_u64().expect("total") - 1)
    );

    let fetched = exec_ok(
        &[
            "kg",
            "graph",
            "review_fix",
            "node",
            "get",
            "concept:expired",
        ],
        dir.path(),
    );
    assert!(fetched.contains("Still Expired"));
}
