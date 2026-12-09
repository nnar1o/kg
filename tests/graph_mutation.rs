mod common;

use assert_cmd::cargo::cargo_bin;
use common::{
    exec_ok, load_graph, temp_workspace, test_graph_root, write_config, write_fixture, write_graph,
};
use kg::{Edge, EdgeProperties, GraphFile, Node, NodeProperties, Note};
use serde_json::Value;
use std::process::Command;

#[test]
fn modify_updates_existing_node_without_duplicate_values() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));
    let output = exec_ok(
        &[
            "kg",
            "fridge",
            "node",
            "modify",
            "concept:temperature",
            "--name",
            "Temperatura Komory",
            "--domain-area",
            "sensing",
            "--provenance",
            "D",
            "--confidence",
            "0.75",
            "--created-at",
            "2026-03-20T01:05:00Z",
            "--importance",
            "0.95",
            "--fact",
            "Alarm po 15 minutach odchylenia",
            "--fact",
            "Alarm po 15 minutach odchylenia",
            "--alias",
            "Temp",
            "--alias",
            "Temp",
            "--source",
            "DOC panel_api.md",
        ],
        dir.path(),
    );
    // Output should show the changes (actual behavior)
    assert!(output.contains("~ node concept:temperature"));
    assert!(output.contains("name: Temperatura Komory"));
    let graph = load_graph(&test_graph_root(dir.path()).join("fridge.json"));
    let node = graph.node_by_id("concept:temperature").expect("node");
    assert_eq!(node.name, "Temperatura Komory");
    assert_eq!(node.properties.alias, vec!["Temp"]);
    assert_eq!(node.properties.domain_area, "sensing");
    assert_eq!(node.properties.provenance, "D");
    assert_eq!(node.properties.confidence, Some(0.75));
    assert_eq!(node.properties.created_at, "2026-03-20T01:05:00Z");
    assert_eq!(node.properties.importance, 0.95);
    assert_eq!(
        node.properties
            .key_facts
            .iter()
            .filter(|fact| fact.as_str() == "Alarm po 15 minutach odchylenia")
            .count(),
        1
    );
    assert!(
        node.source_files
            .iter()
            .any(|source| source == "DOC panel_api.md")
    );
}

#[test]
fn remove_deletes_node_and_incident_edges() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));
    let output = exec_ok(
        &["kg", "fridge", "node", "remove", "process:defrost"],
        dir.path(),
    );
    assert_eq!(output, "- node process:defrost (3 edges removed)\n");
    let graph = load_graph(&test_graph_root(dir.path()).join("fridge.json"));
    assert!(graph.node_by_id("process:defrost").is_none());
    assert!(
        graph
            .edges
            .iter()
            .all(|edge| edge.source_id != "process:defrost" && edge.target_id != "process:defrost")
    );
}

#[test]
fn edge_add_persists_new_edge() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));
    let output = exec_ok(
        &[
            "kg",
            "fridge",
            "edge",
            "add",
            "concept:refrigerator",
            "READS_FROM",
            "datastore:settings_storage",
            "--detail",
            "Lodowka odczytuje ustawienia z pamieci ustawien",
        ],
        dir.path(),
    );
    assert_eq!(
        output,
        "+ edge concept:refrigerator READS_FROM datastore:settings_storage\n"
    );
    let graph = load_graph(&test_graph_root(dir.path()).join("fridge.json"));
    assert!(graph.has_edge(
        "concept:refrigerator",
        "READS_FROM",
        "datastore:settings_storage"
    ));
}

#[test]
fn edge_add_allows_rule_affected_by_bug() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));
    let output = exec_ok(
        &[
            "kg",
            "fridge",
            "edge",
            "add",
            "rule:defrost_schedule_rule",
            "AFFECTED_BY",
            "bug:defrost_sensor_false_trigger",
            "--detail",
            "Regula rozmrazania wymaga poprawki po falszywym alarmie czujnika",
        ],
        dir.path(),
    );
    assert_eq!(
        output,
        "+ edge rule:defrost_schedule_rule AFFECTED_BY bug:defrost_sensor_false_trigger\n"
    );
    let graph = load_graph(&test_graph_root(dir.path()).join("fridge.json"));
    assert!(graph.has_edge(
        "rule:defrost_schedule_rule",
        "AFFECTED_BY",
        "bug:defrost_sensor_false_trigger"
    ));
}

#[test]
fn edge_add_allows_process_available_in_interface() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));
    let output = exec_ok(
        &[
            "kg",
            "fridge",
            "edge",
            "add",
            "process:defrost",
            "AVAILABLE_IN",
            "interface:smart_api",
            "--detail",
            "Proces rozmrazania mozna uruchomic zdalnie przez API serwisowe",
        ],
        dir.path(),
    );
    assert_eq!(
        output,
        "+ edge process:defrost AVAILABLE_IN interface:smart_api\n"
    );
    let graph = load_graph(&test_graph_root(dir.path()).join("fridge.json"));
    assert!(graph.has_edge("process:defrost", "AVAILABLE_IN", "interface:smart_api"));
}

#[test]
fn edge_remove_deletes_existing_edge() {
    let dir = temp_workspace();
    write_fixture(&test_graph_root(dir.path()));
    let output = exec_ok(
        &[
            "kg",
            "fridge",
            "edge",
            "remove",
            "concept:refrigerator",
            "HAS",
            "concept:temperature",
        ],
        dir.path(),
    );
    assert_eq!(
        output,
        "- edge concept:refrigerator HAS concept:temperature\n"
    );
    let graph = load_graph(&test_graph_root(dir.path()).join("fridge.json"));
    assert!(!graph.has_edge("concept:refrigerator", "HAS", "concept:temperature"));
}

fn legacy_generated_graph(dir: &std::path::Path) -> std::path::PathBuf {
    exec_ok(&["kg", "create", "project"], dir);
    let graph_path = test_graph_root(dir).join("project.kg");
    let mut graph = load_graph(&graph_path);
    graph.nodes.push(Node {
        id: "GDIR:src".to_owned(),
        r#type: "GDIR".to_owned(),
        name: "src".to_owned(),
        properties: NodeProperties {
            description: "Legacy generated directory record".to_owned(),
            domain_area: "generated".to_owned(),
            provenance: "U".to_owned(),
            confidence: Some(0.8),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
            importance: 0.5,
            ..NodeProperties::default()
        },
        source_files: vec!["SOURCECODE /nonexistent/kg-test-src".to_owned()],
    });
    graph.nodes.push(Node {
        id: "GFIL:main.rs".to_owned(),
        r#type: "GFIL".to_owned(),
        name: "main.rs".to_owned(),
        properties: NodeProperties {
            description: "Legacy generated file record".to_owned(),
            domain_area: "generated".to_owned(),
            provenance: "U".to_owned(),
            confidence: Some(0.8),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
            importance: 0.5,
            ..NodeProperties::default()
        },
        source_files: Vec::new(),
    });
    graph.edges.push(kg::Edge {
        source_id: "GDIR:src".to_owned(),
        relation: "GHAS".to_owned(),
        target_id: "GFIL:main.rs".to_owned(),
        properties: kg::EdgeProperties::default(),
    });
    graph.notes.push(kg::Note {
        id: "note:legacy".to_owned(),
        node_id: "GDIR:src".to_owned(),
        body: "Legacy note".to_owned(),
        tags: vec!["legacy".to_owned()],
        author: "tester".to_owned(),
        created_at: "2026-01-01T00:00:00Z".to_owned(),
        provenance: "U".to_owned(),
        source_files: Vec::new(),
    });
    write_graph(&graph_path, &graph);
    graph_path
}

#[test]
fn legacy_generated_records_are_read_edited_and_removed_as_static_data() {
    let dir = temp_workspace();
    let graph_path = legacy_generated_graph(dir.path());

    let output = exec_ok(&["kg", "project", "node", "get", "GDIR:src"], dir.path());
    assert!(output.contains("GDIR:src"));
    let output = exec_ok(
        &[
            "kg",
            "project",
            "node",
            "modify",
            "GDIR:src",
            "--name",
            "Renamed legacy directory",
        ],
        dir.path(),
    );
    assert!(output.contains("Renamed legacy directory"));

    let output = exec_ok(
        &["kg", "project", "node", "remove", "GFIL:main.rs"],
        dir.path(),
    );
    assert!(output.contains("GFIL:main.rs"));

    let graph = load_graph(&graph_path);
    assert_eq!(
        graph.node_by_id("GDIR:src").expect("legacy dir").name,
        "Renamed legacy directory"
    );
    assert!(graph.node_by_id("GFIL:main.rs").is_none());
    assert!(!graph.has_edge("GDIR:src", "GHAS", "GFIL:main.rs"));
    assert_eq!(graph.notes.len(), 1, "ordinary notes are preserved");
}

#[test]
fn update_command_is_removed_without_changing_the_graph() {
    let dir = temp_workspace();
    let graph_path = legacy_generated_graph(dir.path());
    let before = std::fs::read(&graph_path).expect("read graph");

    let output = Command::new(cargo_bin("kg"))
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .args(["project", "update"])
        .output()
        .expect("run kg update");

    assert!(!output.status.success(), "update must be unsupported");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unrecognized subcommand") || stderr.contains("unexpected argument"),
        "unexpected error: {stderr}"
    );
    assert_eq!(std::fs::read(&graph_path).expect("read graph"), before);
}

#[test]
fn scan_flags_are_removed_without_changing_the_graph() {
    let dir = temp_workspace();
    let graph_path = legacy_generated_graph(dir.path());
    let before = std::fs::read(&graph_path).expect("read graph");

    for args in [
        vec!["project", "node", "modify", "GDIR:src", "--scan", "false"],
        vec![
            "project",
            "node",
            "add",
            "concept:scanned",
            "--type",
            "Concept",
            "--name",
            "Scanned",
            "--description",
            "Scanned node",
            "--domain-area",
            "test",
            "--provenance",
            "U",
            "--confidence",
            "0.8",
            "--created-at",
            "2026-01-01T00:00:00Z",
            "--source",
            "DOC test.md",
            "--scan",
            "false",
        ],
    ] {
        let output = Command::new(cargo_bin("kg"))
            .current_dir(dir.path())
            .env("HOME", dir.path())
            .args(&args)
            .output()
            .expect("run kg");
        assert!(
            !output.status.success(),
            "scan flag must be unsupported: {args:?}"
        );
        assert_eq!(std::fs::read(&graph_path).expect("read graph"), before);
    }
}

#[test]
fn legacy_generated_node_rendering_fallback_without_explicit_names() {
    let dir = temp_workspace();
    legacy_generated_graph(dir.path());

    let output = exec_ok(&["kg", "project", "node", "get", "GDIR:src"], dir.path());
    assert!(output.contains("GDIR:src") || output.contains("src"));

    let output = exec_ok(
        &["kg", "project", "node", "get", "GFIL:main.rs"],
        dir.path(),
    );
    assert!(output.contains("main.rs"));
}

fn legacy_graph_value() -> Value {
    let mut graph = GraphFile::new("project");
    graph.nodes.push(Node {
        id: "GDIR:src".to_owned(),
        r#type: "GDIR".to_owned(),
        name: "src".to_owned(),
        properties: NodeProperties {
            description: "Legacy generated directory".to_owned(),
            provenance: "U".to_owned(),
            ..NodeProperties::default()
        },
        source_files: vec!["SOURCECODE /definitely/missing/kg-src".to_owned()],
    });
    graph.nodes.push(Node {
        id: "concept:kept".to_owned(),
        r#type: "Concept".to_owned(),
        name: "Kept".to_owned(),
        properties: NodeProperties {
            description: "Ordinary manually authored node".to_owned(),
            domain_area: "knowledge".to_owned(),
            provenance: "U".to_owned(),
            confidence: Some(0.9),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
            importance: 0.7,
            key_facts: vec!["kept fact".to_owned()],
            ..NodeProperties::default()
        },
        source_files: vec!["DOC docs/kept.md".to_owned()],
    });
    graph.edges.push(Edge {
        source_id: "GDIR:src".to_owned(),
        relation: "GHAS".to_owned(),
        target_id: "concept:kept".to_owned(),
        properties: EdgeProperties {
            detail: "legacy generated containment".to_owned(),
            ..EdgeProperties::default()
        },
    });
    graph.notes.push(Note {
        id: "note:legacy".to_owned(),
        node_id: "GDIR:src".to_owned(),
        body: "Legacy note body".to_owned(),
        tags: vec!["legacy".to_owned()],
        author: "tester".to_owned(),
        created_at: "2026-01-01T00:00:00Z".to_owned(),
        provenance: "U".to_owned(),
        source_files: vec!["DOC docs/note.md".to_owned()],
    });
    let mut value: Value =
        serde_json::from_str(&serde_json::to_string(&graph).expect("serialize legacy graph"))
            .expect("legacy graph json");
    for node in value["nodes"].as_array_mut().expect("nodes") {
        let properties = node["properties"].as_object_mut().expect("properties");
        properties.insert("scan".to_owned(), Value::Bool(true));
        properties.insert("scan_ignore_unknown".to_owned(), Value::Bool(true));
        properties.insert("feedback_score".to_owned(), Value::from(4.5));
        properties.insert("feedback_count".to_owned(), Value::from(3));
        properties.insert("feedback_last_ts_ms".to_owned(), Value::from(1234));
    }
    for edge in value["edges"].as_array_mut().expect("edges") {
        let properties = edge["properties"].as_object_mut().expect("properties");
        properties.insert("feedback_score".to_owned(), Value::from(-2.0));
        properties.insert("feedback_count".to_owned(), Value::from(1));
    }
    value
}

#[test]
fn legacy_compressed_kg_round_trip_keeps_records_and_drops_retired_fields() {
    let dir = temp_workspace();
    exec_ok(&["kg", "create", "project"], dir.path());
    let graph_path = test_graph_root(dir.path()).join("project.kg");
    std::fs::write(
        &graph_path,
        "`1 alpha beta gamma\n\
@ GDIR:src\n\
N `1`\n\
D `1` description\n\
- scan true\n\
- scan_ignore_unknown true\n\
- feedback_score 2\n\
- feedback_count 1\n\
- feedback_last_ts_ms 55\n\
S SOURCECODE /definitely/missing/src\n\
\n\
@ K:kept\n\
N Kept\n\
D Ordinary node\n\
E 2026-01-01T00:00:00Z\n\
C 0.9\n\
V 0.7\n\
P U\n\
- domain_area knowledge\n\
- feedback_score 3\n\
- feedback_count 2\n\
S DOC docs/kept.md\n\
> GHAS GDIR:src\n\
\n\
! note:legacy GDIR:src\n\
b Legacy note body\n\
t legacy\n\
s DOC docs/note.md\n",
    )
    .expect("write legacy kg");

    exec_ok(
        &[
            "kg",
            "project",
            "node",
            "modify",
            "concept:kept",
            "--name",
            "Kept Renamed",
        ],
        dir.path(),
    );

    let raw = std::fs::read_to_string(&graph_path).expect("read kg");
    assert!(!raw.to_ascii_lowercase().contains("feedback"));
    assert!(!raw.contains("scan"));
    assert!(raw.contains("GDIR") || raw.contains("src"));
    assert!(!raw.trim().is_empty());

    let graph = load_graph(&graph_path);
    let generated = graph.node_by_id("GDIR:src").expect("legacy generated node");
    assert_eq!(generated.name, "alpha beta gamma");
    assert_eq!(
        generated.properties.description,
        "alpha beta gamma description"
    );
    let kept = graph.node_by_id("concept:kept").expect("ordinary node");
    assert_eq!(kept.name, "Kept Renamed");
    assert_eq!(kept.properties.importance, 0.7);
    assert_eq!(kept.source_files, vec!["DOC docs/kept.md".to_owned()]);
    assert!(graph.has_edge("concept:kept", "GHAS", "GDIR:src"));
    assert_eq!(graph.notes.len(), 1);
    assert_eq!(graph.notes[0].body, "Legacy note body");
    assert_eq!(
        graph.notes[0].source_files,
        vec!["DOC docs/note.md".to_owned()]
    );
}

#[test]
fn legacy_json_round_trip_keeps_records_and_drops_retired_fields() {
    let dir = temp_workspace();
    let json_path = test_graph_root(dir.path()).join("project.json");
    std::fs::create_dir_all(json_path.parent().expect("graph root")).expect("create graph root");
    std::fs::write(
        &json_path,
        serde_json::to_string_pretty(&legacy_graph_value()).expect("json"),
    )
    .expect("write legacy json");

    exec_ok(
        &["kg", "project", "node", "get", "concept:kept"],
        dir.path(),
    );
    let kg_path = json_path.with_extension("kg");
    assert!(!kg_path.exists(), "a read must not migrate a legacy graph");
    exec_ok(
        &[
            "kg",
            "project",
            "node",
            "modify",
            "concept:kept",
            "--importance",
            "0.7",
        ],
        dir.path(),
    );

    let raw = std::fs::read_to_string(&kg_path).expect("migrated kg");
    assert!(!raw.to_ascii_lowercase().contains("feedback"));
    assert!(!raw.contains("scan"));
    let graph = load_graph(&kg_path);
    assert!(graph.node_by_id("GDIR:src").is_some());
    assert_eq!(
        graph
            .node_by_id("concept:kept")
            .expect("kept node")
            .properties
            .importance,
        0.7
    );
    assert!(graph.has_edge("GDIR:src", "GHAS", "concept:kept"));
    assert_eq!(graph.notes.len(), 1);
}

#[test]
fn legacy_redb_round_trip_keeps_records_and_drops_retired_fields() {
    let dir = temp_workspace();
    write_config(
        dir.path(),
        "backend = \"redb\"\ngraphs.project = \"project.db\"\n",
    );
    let db_path = dir.path().join("project.db");
    let raw = serde_json::to_string(&legacy_graph_value()).expect("json");
    let db = redb::Database::create(&db_path).expect("create redb");
    let txn = db.begin_write().expect("write txn");
    {
        let mut table = txn
            .open_table(redb::TableDefinition::<&str, &[u8]>::new("graph"))
            .expect("graph table");
        table
            .insert("current", raw.as_bytes())
            .expect("insert graph");
    }
    txn.commit().expect("commit");
    drop(db);

    exec_ok(
        &[
            "kg",
            "project",
            "node",
            "modify",
            "concept:kept",
            "--name",
            "Kept Renamed",
        ],
        dir.path(),
    );

    let db = redb::Database::open(&db_path).expect("open redb");
    let txn = db.begin_read().expect("read txn");
    let table = txn
        .open_table(redb::TableDefinition::<&str, &[u8]>::new("graph"))
        .expect("graph table");
    let stored = table
        .get("current")
        .expect("read entry")
        .expect("graph entry");
    let text = std::str::from_utf8(stored.value())
        .expect("utf8")
        .to_owned();
    assert!(!text.to_ascii_lowercase().contains("feedback"));
    assert!(!text.contains("scan"));

    let graph: GraphFile = serde_json::from_str(&text).expect("parse redb graph");
    assert!(graph.node_by_id("GDIR:src").is_some());
    assert_eq!(
        graph.node_by_id("concept:kept").expect("kept node").name,
        "Kept Renamed"
    );
    assert!(graph.has_edge("GDIR:src", "GHAS", "concept:kept"));
    assert_eq!(graph.notes.len(), 1);
}
