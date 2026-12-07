use kg::review::{
    FindingCode, ReviewFinding, ReviewReport, Severity, build_report, review_graph, validate_as_of,
    validate_limit,
};
use kg::{Edge, GraphFile, Node, NodeProperties, Note};

fn finding(code: FindingCode, node_ids: &[&str], evidence: &[&str]) -> ReviewFinding {
    ReviewFinding::new(
        code,
        node_ids.iter().map(|id| (*id).to_owned()).collect(),
        Vec::new(),
        evidence.iter().map(|item| (*item).to_owned()).collect(),
        "question".to_owned(),
    )
}

fn fixture_graph() -> GraphFile {
    GraphFile::new("review-test")
}

fn complete_node(id: &str) -> Node {
    Node {
        id: id.to_owned(),
        r#type: "Concept".to_owned(),
        name: id.to_owned(),
        properties: NodeProperties {
            description: "described".to_owned(),
            key_facts: vec!["fact".to_owned()],
            provenance: "U".to_owned(),
            ..NodeProperties::default()
        },
        source_files: vec!["DOC docs/note.md".to_owned()],
    }
}

fn connect(graph: &mut GraphFile, source: &str, relation: &str, target: &str) {
    graph.edges.push(Edge {
        source_id: source.to_owned(),
        relation: relation.to_owned(),
        target_id: target.to_owned(),
        properties: Default::default(),
    });
}

fn codes(report: &ReviewReport) -> Vec<&str> {
    report
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect()
}

#[test]
fn review_reports_dangling_edge_reference() {
    let mut graph = fixture_graph();
    graph.nodes.push(complete_node("concept:alpha"));
    connect(&mut graph, "concept:alpha", "HAS", "concept:missing");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    let finding = report
        .findings
        .iter()
        .find(|finding| finding.code == FindingCode::InvalidReference)
        .expect("invalid reference");
    assert_eq!(finding.severity, Severity::Error);
    assert!(finding.node_ids.contains(&"concept:missing".to_owned()));
    assert_eq!(
        finding.edge_keys,
        vec!["concept:alpha|HAS|concept:missing".to_owned()]
    );
    assert!(
        finding
            .evidence
            .iter()
            .any(|item| item.contains("concept:missing"))
    );
}

#[test]
fn review_reports_dangling_note_reference() {
    let mut graph = fixture_graph();
    graph.nodes.push(complete_node("concept:alpha"));
    graph.notes.push(Note {
        id: "note:orphan".to_owned(),
        node_id: "concept:missing".to_owned(),
        ..Note::default()
    });

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    let finding = report
        .findings
        .iter()
        .find(|finding| finding.code == FindingCode::InvalidReference)
        .expect("invalid note reference");
    assert_eq!(finding.node_ids, vec!["concept:missing".to_owned()]);
    assert!(finding.question.contains("note:orphan"));
}

#[test]
fn review_reports_unparseable_validity_field() {
    let mut graph = fixture_graph();
    let mut alpha = complete_node("concept:alpha");
    alpha.properties.valid_from = "next week".to_owned();
    graph.nodes.push(alpha);
    graph.nodes.push(complete_node("concept:beta"));
    connect(&mut graph, "concept:alpha", "HAS", "concept:beta");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    let finding = report
        .findings
        .iter()
        .find(|finding| finding.code == FindingCode::InvalidValidityRange)
        .expect("invalid range");
    assert_eq!(finding.severity, Severity::Error);
    assert!(finding.evidence.contains(&"field=valid_from".to_owned()));
    assert!(finding.evidence.contains(&"value=next week".to_owned()));
}

#[test]
fn review_reports_reversed_validity_range() {
    let mut graph = fixture_graph();
    let mut alpha = complete_node("concept:alpha");
    alpha.properties.valid_from = "2026-05-01".to_owned();
    alpha.properties.valid_to = "2026-04-01".to_owned();
    graph.nodes.push(alpha);
    graph.nodes.push(complete_node("concept:beta"));
    connect(&mut graph, "concept:alpha", "HAS", "concept:beta");

    let report = review_graph(&graph, "2026-06-01T00:00:00Z", 50, None).expect("review");

    let finding = report
        .findings
        .iter()
        .find(|finding| finding.code == FindingCode::InvalidValidityRange)
        .expect("invalid range");
    assert!(
        finding
            .evidence
            .contains(&"valid_from > valid_to".to_owned())
    );
    // A malformed range must not also claim the record is expired.
    assert!(
        !report
            .findings
            .iter()
            .any(|finding| finding.code == FindingCode::ExpiredValidity)
    );
}

#[test]
fn review_reports_expired_but_not_current_records() {
    let mut graph = fixture_graph();
    let mut expired = complete_node("concept:expired");
    expired.properties.valid_to = "2026-04-01".to_owned();
    graph.nodes.push(expired);
    let mut current = complete_node("concept:current");
    current.properties.valid_to = "2026-06-01".to_owned();
    graph.nodes.push(current);
    connect(&mut graph, "concept:expired", "HAS", "concept:current");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    let expired_findings: Vec<&ReviewFinding> = report
        .findings
        .iter()
        .filter(|finding| finding.code == FindingCode::ExpiredValidity)
        .collect();
    assert_eq!(expired_findings.len(), 1);
    assert_eq!(
        expired_findings[0].node_ids,
        vec!["concept:expired".to_owned()]
    );
    assert!(
        expired_findings[0]
            .evidence
            .contains(&"valid_to=2026-04-01".to_owned())
    );
    assert!(expired_findings[0].question.contains("2026-04-01"));
}

#[test]
fn review_reports_missing_fields_as_information() {
    let mut graph = fixture_graph();
    let mut sparse = complete_node("concept:sparse");
    sparse.properties.description.clear();
    sparse.properties.key_facts.clear();
    sparse.source_files.clear();
    graph.nodes.push(sparse);
    graph.nodes.push(complete_node("concept:beta"));
    connect(&mut graph, "concept:sparse", "HAS", "concept:beta");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    for (code, field) in [
        (FindingCode::MissingDescription, "field=description"),
        (FindingCode::MissingFacts, "field=key_facts"),
        (FindingCode::MissingSource, "field=source_files"),
    ] {
        let finding = report
            .findings
            .iter()
            .find(|finding| finding.code == code)
            .unwrap_or_else(|| panic!("missing {code:?} finding"));
        assert_eq!(finding.severity, Severity::Info);
        assert_eq!(finding.node_ids, vec!["concept:sparse".to_owned()]);
        assert_eq!(finding.evidence, vec![field.to_owned()]);
    }
}

#[test]
fn review_excludes_internal_metadata_and_feature_fields() {
    let mut graph = fixture_graph();
    graph.nodes.push(Node {
        id: "^:graph_info".to_owned(),
        r#type: "^".to_owned(),
        name: "Graph Metadata".to_owned(),
        properties: NodeProperties::default(),
        source_files: Vec::new(),
    });
    let mut feature = complete_node("feature:alpha");
    feature.r#type = "Feature".to_owned();
    feature.properties.description.clear();
    feature.properties.key_facts.clear();
    graph.nodes.push(feature);
    graph.nodes.push(complete_node("concept:beta"));
    connect(&mut graph, "feature:alpha", "HAS", "concept:beta");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    assert!(
        !report
            .findings
            .iter()
            .any(|finding| { finding.node_ids.contains(&"^:graph_info".to_owned()) })
    );
    assert!(!report.findings.iter().any(|finding| {
        matches!(
            finding.code,
            FindingCode::MissingDescription | FindingCode::MissingFacts
        ) && finding.node_ids.contains(&"feature:alpha".to_owned())
    }));
}

#[test]
fn review_adapts_duplicate_candidates_with_evidence() {
    let mut graph = fixture_graph();
    let mut left = complete_node("concept:smart_fridge");
    left.name = "Smart Fridge".to_owned();
    graph.nodes.push(left);
    let mut right = complete_node("concept:smart_fridge_api");
    right.name = "Smart Fridge API".to_owned();
    graph.nodes.push(right);
    connect(
        &mut graph,
        "concept:smart_fridge",
        "HAS",
        "concept:smart_fridge_api",
    );

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    let finding = report
        .findings
        .iter()
        .find(|finding| finding.code == FindingCode::DuplicateCandidate)
        .expect("duplicate candidate");
    assert_eq!(finding.severity, Severity::Warning);
    assert_eq!(
        finding.node_ids,
        vec![
            "concept:smart_fridge".to_owned(),
            "concept:smart_fridge_api".to_owned()
        ]
    );
    assert!(
        finding
            .evidence
            .iter()
            .any(|item| item.starts_with("similarity="))
    );
    assert!(finding.question.contains("distinct concepts"));
}

#[test]
fn review_excludes_generated_nodes_from_duplicate_candidates() {
    let mut graph = fixture_graph();
    for index in 0..2 {
        let mut node = complete_node(&format!("G1:gen{index}"));
        node.r#type = "G1".to_owned();
        node.name = "Generated Temp".to_owned();
        graph.nodes.push(node);
    }
    graph.nodes.push(complete_node("concept:beta"));
    connect(&mut graph, "G1:gen0", "HAS", "concept:beta");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    assert!(
        !report
            .findings
            .iter()
            .any(|finding| finding.code == FindingCode::DuplicateCandidate)
    );
}

#[test]
fn review_adapts_edge_gaps_with_expected_relation() {
    let mut graph = fixture_graph();
    let mut store = complete_node("datastore:cache");
    store.r#type = "DataStore".to_owned();
    graph.nodes.push(store);
    let mut process = complete_node("process:sync");
    process.r#type = "Process".to_owned();
    graph.nodes.push(process);
    graph.nodes.push(complete_node("concept:beta"));
    connect(&mut graph, "concept:beta", "HAS", "datastore:cache");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    let store_gap = report
        .findings
        .iter()
        .find(|finding| {
            finding.code == FindingCode::EdgeGap
                && finding.node_ids == vec!["datastore:cache".to_owned()]
        })
        .expect("datastore gap");
    assert!(
        store_gap
            .evidence
            .contains(&"expected_relation=STORED_IN".to_owned())
    );
    assert!(store_gap.question.contains("stored"));

    let process_gap = report
        .findings
        .iter()
        .find(|finding| {
            finding.code == FindingCode::EdgeGap
                && finding.node_ids == vec!["process:sync".to_owned()]
        })
        .expect("process gap");
    assert!(
        process_gap
            .evidence
            .contains(&"observed=no incoming edge".to_owned())
    );
}

#[test]
fn review_does_not_guess_semantic_contradictions() {
    let mut graph = fixture_graph();
    let mut alpha = complete_node("concept:alpha");
    alpha.properties.key_facts = vec![
        "the door is open".to_owned(),
        "the door is closed".to_owned(),
    ];
    graph.nodes.push(alpha);
    graph.nodes.push(complete_node("concept:beta"));
    connect(&mut graph, "concept:alpha", "HAS", "concept:beta");

    let report = review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

    assert!(
        codes(&report).is_empty(),
        "unexpected findings: {:?}",
        codes(&report)
    );
}

#[test]
fn build_report_sorts_by_severity_then_code_then_ids() {
    let findings = vec![
        finding(
            FindingCode::MissingDescription,
            &["concept:z"],
            &["field=description"],
        ),
        finding(
            FindingCode::EdgeGap,
            &["process:b"],
            &["expected_relation=USES"],
        ),
        finding(
            FindingCode::InvalidReference,
            &["concept:b"],
            &["edge.target_id=concept:b"],
        ),
        finding(
            FindingCode::EdgeGap,
            &["process:a"],
            &["expected_relation=USES"],
        ),
        finding(
            FindingCode::InvalidReference,
            &["concept:a"],
            &["edge.source_id=concept:a"],
        ),
    ];

    let report = build_report(&fixture_graph(), "2026-05-01T00:00:00Z", 10, findings);
    let ordered: Vec<(&str, &str)> = report
        .findings
        .iter()
        .map(|item| (item.code.as_str(), item.node_ids[0].as_str()))
        .collect();

    assert_eq!(
        ordered,
        vec![
            ("INVALID_REFERENCE", "concept:a"),
            ("INVALID_REFERENCE", "concept:b"),
            ("EDGE_GAP", "process:a"),
            ("EDGE_GAP", "process:b"),
            ("MISSING_DESCRIPTION", "concept:z"),
        ]
    );
    assert_eq!(report.findings[0].severity, Severity::Error);
    assert_eq!(report.findings[4].severity, Severity::Info);
}

#[test]
fn build_report_deduplicates_identical_findings() {
    let findings = vec![
        finding(
            FindingCode::MissingFacts,
            &["concept:a"],
            &["field=key_facts"],
        ),
        finding(
            FindingCode::MissingFacts,
            &["concept:a"],
            &["field=key_facts"],
        ),
    ];

    let report = build_report(&fixture_graph(), "2026-05-01T00:00:00Z", 10, findings);

    assert_eq!(report.total_findings, 1);
    assert_eq!(report.shown, 1);
}

#[test]
fn build_report_reports_total_before_limit() {
    let findings: Vec<ReviewFinding> = (0..5)
        .map(|index| {
            ReviewFinding::new(
                FindingCode::MissingDescription,
                vec![format!("concept:n{index}")],
                Vec::new(),
                vec!["field=description".to_owned()],
                "question".to_owned(),
            )
        })
        .collect();

    let report = build_report(&fixture_graph(), "2026-05-01T00:00:00Z", 2, findings);

    assert_eq!(report.total_findings, 5);
    assert_eq!(report.shown, 2);
    assert_eq!(report.findings.len(), 2);
    assert_eq!(report.counts_by_code.get("MISSING_DESCRIPTION"), Some(&5));
}

#[test]
fn build_report_normalizes_subject_order() {
    let report = build_report(
        &fixture_graph(),
        "2026-05-01T00:00:00Z",
        10,
        vec![finding(
            FindingCode::DuplicateCandidate,
            &["concept:z", "concept:a", "concept:a"],
            &["similarity=0.90"],
        )],
    );

    assert_eq!(
        report.findings[0].node_ids,
        vec!["concept:a".to_owned(), "concept:z".to_owned()]
    );
}

#[test]
fn validate_as_of_rejects_non_rfc3339_values() {
    assert!(validate_as_of("2026-05-01T00:00:00Z").is_ok());
    assert!(validate_as_of("2026-05-01").is_err());
    assert!(validate_as_of("2026-05-01 00:00:00").is_err());
}

#[test]
fn validate_limit_rejects_zero() {
    assert!(validate_limit(1).is_ok());
    assert!(validate_limit(0).is_err());
}
