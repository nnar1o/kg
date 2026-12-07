use std::path::Path;

use kg::{Edge, EdgeProperties, GraphFile, Node, NodeProperties, validate_graph};

fn concept(id: &str, source_files: Vec<&str>) -> Node {
    Node {
        id: id.to_owned(),
        r#type: "Concept".to_owned(),
        name: id.replace("concept:", ""),
        properties: NodeProperties {
            provenance: "U".to_owned(),
            ..NodeProperties::default()
        },
        source_files: source_files.into_iter().map(str::to_owned).collect(),
    }
}

#[test]
fn public_validator_rejects_empty_node_source_files() {
    let mut graph = GraphFile::new("validation-api");
    graph.nodes.push(concept("concept:alpha", Vec::new()));

    let report = validate_graph(&graph, Path::new("."), false, None);

    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("missing source_files"))
    );
}

#[test]
fn public_validator_rejects_malformed_edge_endpoint() {
    let mut graph = GraphFile::new("validation-api");
    graph.nodes.push(concept("concept:alpha", vec!["alpha.md"]));
    graph.edges.push(Edge {
        source_id: "concept:alpha".to_owned(),
        relation: "USES".to_owned(),
        target_id: "concept:missing".to_owned(),
        properties: EdgeProperties::default(),
    });

    let report = validate_graph(&graph, Path::new("."), false, None);

    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("edge target missing"))
    );
}
