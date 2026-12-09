//! Read-only session contract used by kg-tui (12.4): legacy JSON graphs load
//! without migration or sidecar writes; searches return shared-API hits.

use std::path::PathBuf;

use kg::GraphFile;
use kg::search::{QuerySpec, SearchOptions, SearchRequest, SearchSession};

fn legacy_graph() -> GraphFile {
    let mut g = GraphFile::new("legacy");
    g.nodes.push(kg::Node {
        id: "concept:alpha".into(),
        r#type: "Concept".into(),
        name: "Alpha query".into(),
        properties: kg::NodeProperties {
            description: "query term".into(),
            ..Default::default()
        },
        source_files: vec!["a.rs".into()],
    });
    g
}

#[test]
fn readonly_open_of_legacy_json_does_not_migrate_or_write() {
    let dir = tempfile::tempdir().expect("tempdir");
    let graphs = dir.path().join(".kg").join("graphs");
    std::fs::create_dir_all(&graphs).expect("mkdir");
    let json_path = graphs.join("legacy.json");
    legacy_graph().save(&json_path).expect("save json");

    let mut session =
        SearchSession::open_readonly(dir.path(), json_path.to_str().expect("utf8"), false)
            .expect("readonly open");
    assert!(
        !graphs.join("legacy.kg").exists(),
        "readonly open must not migrate JSON to .kg"
    );
    let entries: Vec<String> = std::fs::read_dir(&graphs)
        .expect("read graphs")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["legacy.json".to_string()]);

    let resp = session
        .search(&SearchRequest {
            queries: vec![QuerySpec {
                text: "query".into(),
                offset: 0,
            }],
            options: SearchOptions {
                limit: 20,
                ..Default::default()
            },
        })
        .expect("search");
    let hits = &resp.pages[0].hits;
    assert!(
        hits.iter().any(|h| h.id == "concept:alpha"),
        "hits: {hits:?}"
    );
    assert!(hits.iter().all(|h| h.score.is_some()));
    let _ = PathBuf::from(".");
}

#[test]
fn readonly_open_of_kg_graph_by_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    let graphs = dir.path().join(".kg").join("graphs");
    std::fs::create_dir_all(&graphs).expect("mkdir");
    let kg_path = graphs.join("native.kg");
    legacy_graph().save(&kg_path).expect("save kg");

    // Explicit path form (also accepted by the TUI graph selector).
    let session = SearchSession::open_readonly(dir.path(), kg_path.to_str().expect("utf8"), false)
        .expect("readonly open by path");
    assert!(
        session
            .snapshot()
            .id()
            .canonical_path
            .ends_with("native.kg")
    );
}
