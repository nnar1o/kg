//! Field-by-field data-integrity coverage for hand-authored legacy fixtures.
//!
//! The fixtures are authored by hand (the redb one stores a hand-written JSON
//! payload) and never produced by the serializer under test.

use std::collections::BTreeMap;
use std::path::Path;

use kg::{Edge, GraphFile, Node, NodeProperties, Note};
use tempfile::TempDir;

const LEGACY_JSON: &str = include_str!("fixtures/data_integrity/legacy_full.json");
const LEGACY_KG: &str = include_str!("fixtures/data_integrity/legacy_full.kg");

fn write_fixture(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write fixture");
    path
}

fn node_map(graph: &GraphFile) -> BTreeMap<&str, &Node> {
    graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect()
}

fn edge_map(graph: &GraphFile) -> BTreeMap<(String, String, String), &Edge> {
    graph
        .edges
        .iter()
        .map(|edge| {
            (
                (
                    edge.source_id.clone(),
                    edge.relation.clone(),
                    edge.target_id.clone(),
                ),
                edge,
            )
        })
        .collect()
}

fn note_map(graph: &GraphFile) -> BTreeMap<&str, &Note> {
    graph
        .notes
        .iter()
        .map(|note| (note.id.as_str(), note))
        .collect()
}

fn sorted_deduped(mut values: Vec<String>) -> Vec<String> {
    values.sort_by_key(|value| value.to_lowercase());
    values.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    values
}

fn assert_node_equal(actual: &Node, expected: &Node) {
    assert_eq!(actual.id, expected.id, "node id");
    assert_eq!(
        actual.r#type, expected.r#type,
        "node type for {}",
        expected.id
    );
    assert_eq!(actual.name, expected.name, "node name for {}", expected.id);
    let a = &actual.properties;
    let e = &expected.properties;
    assert_eq!(
        a.description, e.description,
        "description for {}",
        expected.id
    );
    assert_eq!(
        a.domain_area, e.domain_area,
        "domain_area for {}",
        expected.id
    );
    assert_eq!(a.provenance, e.provenance, "provenance for {}", expected.id);
    assert_eq!(a.confidence, e.confidence, "confidence for {}", expected.id);
    assert_eq!(a.created_at, e.created_at, "created_at for {}", expected.id);
    assert_eq!(a.importance, e.importance, "importance for {}", expected.id);
    assert_eq!(
        sorted_deduped(a.key_facts.clone()),
        sorted_deduped(e.key_facts.clone()),
        "key_facts for {}",
        expected.id
    );
    assert_eq!(
        sorted_deduped(a.alias.clone()),
        sorted_deduped(e.alias.clone()),
        "alias for {}",
        expected.id
    );
    assert_eq!(a.valid_from, e.valid_from, "valid_from for {}", expected.id);
    assert_eq!(a.valid_to, e.valid_to, "valid_to for {}", expected.id);
    assert_eq!(
        sorted_deduped(actual.source_files.clone()),
        sorted_deduped(expected.source_files.clone()),
        "source_files for {}",
        expected.id
    );
}

fn assert_edge_equal(actual: &Edge, expected: &Edge) {
    assert_eq!(
        actual.properties.detail, expected.properties.detail,
        "edge detail for {} {} {}",
        expected.source_id, expected.relation, expected.target_id
    );
    assert_eq!(
        actual.properties.valid_from, expected.properties.valid_from,
        "edge valid_from"
    );
    assert_eq!(
        actual.properties.valid_to, expected.properties.valid_to,
        "edge valid_to"
    );
    assert_eq!(
        actual.properties.bidirectional, expected.properties.bidirectional,
        "edge bidirectional"
    );
    assert_eq!(
        actual.properties.score_components, expected.properties.score_components,
        "edge score_components"
    );
}

fn assert_note_equal(actual: &Note, expected: &Note) {
    assert_eq!(actual.node_id, expected.node_id, "note node_id");
    assert_eq!(actual.body, expected.body, "note body");
    assert_eq!(
        sorted_deduped(actual.tags.clone()),
        sorted_deduped(expected.tags.clone()),
        "note tags"
    );
    assert_eq!(actual.author, expected.author, "note author");
    assert_eq!(actual.created_at, expected.created_at, "note created_at");
    assert_eq!(actual.provenance, expected.provenance, "note provenance");
    assert_eq!(
        sorted_deduped(actual.source_files.clone()),
        sorted_deduped(expected.source_files.clone()),
        "note source_files"
    );
}

fn assert_semantically_equal(actual: &GraphFile, expected: &GraphFile) {
    let actual_nodes = node_map(actual);
    let expected_nodes = node_map(expected);
    assert_eq!(
        actual_nodes.len(),
        expected_nodes.len(),
        "node count: actual ids {:?}, expected ids {:?}",
        actual_nodes.keys().collect::<Vec<_>>(),
        expected_nodes.keys().collect::<Vec<_>>()
    );
    for (id, expected_node) in &expected_nodes {
        let actual_node = actual_nodes
            .get(id)
            .unwrap_or_else(|| panic!("missing node {id}"));
        assert_node_equal(actual_node, expected_node);
    }

    let actual_edges = edge_map(actual);
    let expected_edges = edge_map(expected);
    assert_eq!(
        actual_edges.len(),
        expected_edges.len(),
        "edge count: actual {:?}, expected {:?}",
        actual_edges.keys().collect::<Vec<_>>(),
        expected_edges.keys().collect::<Vec<_>>()
    );
    for (key, expected_edge) in &expected_edges {
        let actual_edge = actual_edges
            .get(key)
            .unwrap_or_else(|| panic!("missing edge {key:?}"));
        assert_edge_equal(actual_edge, expected_edge);
    }

    let actual_notes = note_map(actual);
    let expected_notes = note_map(expected);
    assert_eq!(actual_notes.len(), expected_notes.len(), "note count");
    for (id, expected_note) in &expected_notes {
        let actual_note = actual_notes
            .get(id)
            .unwrap_or_else(|| panic!("missing note {id}"));
        assert_note_equal(actual_note, expected_note);
    }
}

fn load_json_fixture(dir: &Path) -> GraphFile {
    let path = write_fixture(dir, "legacy_full.json", LEGACY_JSON);
    GraphFile::load(&path).expect("load JSON fixture")
}

#[test]
fn json_fixture_round_trips_through_kg_without_losing_fields() {
    let dir = TempDir::new().expect("tempdir");
    let expected = load_json_fixture(dir.path());
    let kg_path = dir.path().join("legacy_full.kg");
    expected.save(&kg_path).expect("save kg");

    let raw = std::fs::read_to_string(&kg_path).expect("read kg");
    assert!(!raw.contains("feedback"), "retired field written: {raw}");
    assert!(!raw.contains("scan_ignore_unknown"));

    let actual = GraphFile::load(&kg_path).expect("reload kg");
    assert_semantically_equal(&actual, &expected);
}

#[test]
fn compressed_legacy_kg_round_trips_without_losing_fields() {
    let dir = TempDir::new().expect("tempdir");
    let fixture = write_fixture(dir.path(), "legacy_full.kg", LEGACY_KG);
    let expected = GraphFile::load(&fixture).expect("load compressed legacy kg");
    assert!(
        expected
            .node_by_id("GDIR:src")
            .expect("generated node")
            .properties
            .description
            .contains("Legacy generated directory")
    );

    let saved = dir.path().join("out");
    std::fs::create_dir_all(&saved).expect("out dir");
    let saved = saved.join("legacy_full.kg");
    expected.save(&saved).expect("resave");
    let actual = GraphFile::load(&saved).expect("reload");
    assert_semantically_equal(&actual, &expected);
}

#[test]
fn generated_record_edit_preserves_every_supported_field() {
    let dir = TempDir::new().expect("tempdir");
    let mut graph = load_json_fixture(dir.path());
    let generated = graph.node_by_id_mut("GDIR:src").expect("generated node");
    generated.properties.description = "edited generated description".to_owned();
    let path = dir.path().join("edited.kg");
    graph.save(&path).expect("save");
    let actual = GraphFile::load(&path).expect("reload");
    let node = actual.node_by_id("GDIR:src").expect("generated node");
    assert_eq!(node.properties.description, "edited generated description");
    assert_eq!(node.properties.domain_area, "legacy_scan");
    assert_eq!(node.properties.provenance, "U");
    assert_eq!(node.properties.confidence, Some(0.75));
    assert_eq!(node.properties.created_at, "2026-01-02T03:04:05Z");
    assert_eq!(node.properties.importance, 0.9);
    assert_eq!(node.properties.valid_from, "2025-01-01");
    assert_eq!(node.properties.valid_to, "2027-01-01");
    assert_eq!(
        sorted_deduped(node.source_files.clone()),
        vec!["SOURCECODE docs/src".to_owned()]
    );
}

#[test]
fn unrelated_edit_preserves_generated_and_note_metadata() {
    let dir = TempDir::new().expect("tempdir");
    let mut graph = load_json_fixture(dir.path());
    graph
        .node_by_id_mut("concept:refrigerator")
        .expect("ordinary node")
        .name = "Refrigerator edited".to_owned();
    let path = dir.path().join("edited.kg");
    graph.save(&path).expect("save");
    let actual = GraphFile::load(&path).expect("reload");
    let generated = actual.node_by_id("GDIR:src").expect("generated node");
    assert_eq!(generated.properties.importance, 0.9);
    assert_eq!(generated.properties.confidence, Some(0.75));
    assert_eq!(
        generated.properties.description,
        "Legacy generated directory metadata that must survive a save"
    );
    let note = &actual.notes[0];
    assert_eq!(note.body, "Legacy note body\nsecond line");
    assert_eq!(note.author, "alice");
    assert_eq!(note.created_at, "1712345678");
    assert_eq!(note.provenance, "U");
    assert_eq!(note.source_files, vec!["DOC docs/note.md".to_owned()]);
}

#[test]
fn export_then_reload_preserves_every_supported_value() {
    let dir = TempDir::new().expect("tempdir");
    let expected = load_json_fixture(dir.path());
    let json = serde_json::to_string_pretty(&expected).expect("serialize export");
    let export = write_fixture(dir.path(), "export.json", &json);
    let actual = GraphFile::load(&export).expect("reload export");
    assert_semantically_equal(&actual, &expected);
}

#[test]
fn default_importance_is_not_mistaken_for_missing_metadata() {
    let mut node = Node {
        id: "concept:default".to_owned(),
        r#type: "Concept".to_owned(),
        name: "Default".to_owned(),
        properties: NodeProperties::default(),
        source_files: vec!["DOC unit".to_owned()],
    };
    assert_eq!(node.properties.importance, 0.5);
    node.properties.importance = 0.0;
    let dir = TempDir::new().expect("tempdir");
    let mut graph = GraphFile::new("defaults");
    graph.nodes.push(node);
    graph.refresh_counts();
    let path = dir.path().join("defaults.kg");
    graph.save(&path).expect("save");
    let loaded = GraphFile::load(&path).expect("load");
    assert_eq!(
        loaded
            .node_by_id("concept:default")
            .expect("node")
            .properties
            .importance,
        0.0
    );
}
