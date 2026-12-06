//! Deterministic, evidence-based knowledge review.
//!
//! The review is a read-only aggregation layer over existing validation and
//! quality signals. It never rewrites the graph, guesses semantic
//! contradictions or calls an external service.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::analysis::{duplicate_candidates, edge_gaps};
use crate::graph::GraphFile;
use crate::schema::{GraphSchema, SchemaViolation};
use crate::time_util::normalize_validity_timestamp;
use crate::validate::{
    ValidationIssue, ValidationIssueKind, ValidationSeverity, is_generated_node_type,
    is_valid_iso_utc_timestamp, validate_graph,
};

/// Default number of findings returned by `quality review`.
pub const DEFAULT_REVIEW_LIMIT: usize = 50;

/// Severity of a review finding. Declaration order is the stable sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// Stable machine-readable finding codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FindingCode {
    /// Dangling edge endpoint or note reference.
    InvalidReference,
    /// Existing validator reported a structural schema violation.
    SchemaViolation,
    /// `valid_from`/`valid_to` cannot be parsed or are in the wrong order.
    InvalidValidityRange,
    /// `valid_to` is earlier than the requested `as_of`.
    ExpiredValidity,
    /// Node has no description.
    MissingDescription,
    /// Node has no key facts.
    MissingFacts,
    /// Node has no source files although its type requires them.
    MissingSource,
    /// Existing duplicate report found two similar nodes.
    DuplicateCandidate,
    /// Existing edge-gap report found a missing expected relation.
    EdgeGap,
}

impl FindingCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidReference => "INVALID_REFERENCE",
            Self::SchemaViolation => "SCHEMA_VIOLATION",
            Self::InvalidValidityRange => "INVALID_VALIDITY_RANGE",
            Self::ExpiredValidity => "EXPIRED_VALIDITY",
            Self::MissingDescription => "MISSING_DESCRIPTION",
            Self::MissingFacts => "MISSING_FACTS",
            Self::MissingSource => "MISSING_SOURCE",
            Self::DuplicateCandidate => "DUPLICATE_CANDIDATE",
            Self::EdgeGap => "EDGE_GAP",
        }
    }

    pub fn severity(self) -> Severity {
        match self {
            Self::InvalidReference | Self::SchemaViolation | Self::InvalidValidityRange => {
                Severity::Error
            }
            Self::ExpiredValidity | Self::DuplicateCandidate | Self::EdgeGap => Severity::Warning,
            Self::MissingDescription | Self::MissingFacts | Self::MissingSource => Severity::Info,
        }
    }
}

/// One actionable, evidence-backed finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewFinding {
    pub code: FindingCode,
    pub severity: Severity,
    pub node_ids: Vec<String>,
    pub edge_keys: Vec<String>,
    pub evidence: Vec<String>,
    pub question: String,
}

impl ReviewFinding {
    /// Build a finding, normalizing subject identifiers to a stable order.
    pub fn new(
        code: FindingCode,
        node_ids: Vec<String>,
        edge_keys: Vec<String>,
        evidence: Vec<String>,
        question: String,
    ) -> Self {
        Self {
            code,
            severity: code.severity(),
            node_ids: sorted_unique(node_ids),
            edge_keys: sorted_unique(edge_keys),
            evidence,
            question,
        }
    }

    fn sort_key(&self) -> (Severity, &'static str, String, String, String) {
        (
            self.severity,
            self.code.as_str(),
            self.node_ids.join("\u{1f}"),
            self.edge_keys.join("\u{1f}"),
            self.evidence.join("\u{1f}"),
        )
    }

    fn dedup_key(&self) -> (&'static str, String, String, String) {
        (
            self.code.as_str(),
            self.node_ids.join("\u{1f}"),
            self.edge_keys.join("\u{1f}"),
            self.evidence.join("\u{1f}"),
        )
    }
}

fn sorted_unique(values: Vec<String>) -> Vec<String> {
    let set: BTreeSet<String> = values.into_iter().filter(|v| !v.is_empty()).collect();
    set.into_iter().collect()
}

/// Deterministic, bounded review report.
#[derive(Debug, Clone, Serialize)]
pub struct ReviewReport {
    pub graph: String,
    pub as_of: String,
    pub total_findings: usize,
    pub shown: usize,
    pub counts_by_code: BTreeMap<String, usize>,
    pub findings: Vec<ReviewFinding>,
}

/// Validate the explicit review timestamp.
pub fn validate_as_of(value: &str) -> Result<()> {
    if !is_valid_iso_utc_timestamp(value) {
        bail!("invalid --as-of '{value}' (expected RFC3339 UTC, e.g. 2026-01-31T00:00:00Z)");
    }
    Ok(())
}

/// Validate the requested limit. A review always returns at least one finding.
pub fn validate_limit(limit: usize) -> Result<()> {
    if limit == 0 {
        bail!("invalid --limit 0 (expected a positive integer)");
    }
    Ok(())
}

const QUESTION_INVALID_REFERENCE: &str =
    "Should the missing reference be created, or should it be removed?";
const QUESTION_SCHEMA: &str =
    "Should this record be corrected to satisfy the schema, or is the recorded value intentional?";
const QUESTION_INVALID_RANGE: &str =
    "What are the correct valid_from and valid_to dates for this record?";
const QUESTION_MISSING_DESCRIPTION: &str = "What concise description should this node have?";
const QUESTION_MISSING_FACTS: &str = "Which key facts should this node record?";
const QUESTION_MISSING_SOURCE: &str = "Which source documents this node?";
const DUPLICATE_THRESHOLD: f64 = 0.85;

/// Run a deterministic review of `graph` as observed at `as_of`.
///
/// The review is read-only: it returns findings and leaves the graph untouched.
pub fn review_graph(
    graph: &GraphFile,
    as_of: &str,
    limit: usize,
    schema: Option<&GraphSchema>,
) -> Result<ReviewReport> {
    validate_as_of(as_of)?;
    validate_limit(limit)?;

    let internal = internal_node_ids(graph);
    let mut findings = Vec::new();
    collect_validation_findings(graph, schema, &internal, &mut findings);
    collect_reference_findings(graph, &internal, &mut findings);
    collect_temporal_findings(graph, as_of, &internal, &mut findings);
    collect_quality_findings(graph, &internal, &mut findings);

    Ok(build_report(graph, as_of, limit, findings))
}

/// Internal metadata and generated records are not reviewed.
fn internal_node_ids(graph: &GraphFile) -> BTreeSet<&str> {
    graph
        .nodes
        .iter()
        .filter(|node| node.r#type == "^" || is_generated_node_type(&node.r#type))
        .map(|node| node.id.as_str())
        .collect()
}

fn touches_internal(internal: &BTreeSet<&str>, node_ids: &[String]) -> bool {
    node_ids
        .iter()
        .any(|node_id| internal.contains(node_id.as_str()))
}

fn collect_validation_findings(
    graph: &GraphFile,
    schema: Option<&GraphSchema>,
    internal: &BTreeSet<&str>,
    findings: &mut Vec<ReviewFinding>,
) {
    let report = validate_graph(graph, Path::new("."), false, None);
    for issue in &report.issues {
        if touches_internal(internal, &issue.node_ids) {
            continue;
        }
        if let Some(finding) = validation_issue_finding(issue) {
            findings.push(finding);
        }
    }

    if let Some(schema) = schema {
        for violation in schema.validate_graph(graph) {
            let finding = schema_violation_finding(&violation);
            if !touches_internal(internal, &finding.node_ids) {
                findings.push(finding);
            }
        }
    }
}

fn validation_issue_finding(issue: &ValidationIssue) -> Option<ReviewFinding> {
    let node_ids = issue.node_ids.clone();
    let edge_keys: Vec<String> = issue.edge_key.iter().cloned().collect();

    match issue.kind {
        ValidationIssueKind::MissingSourceFiles => Some(ReviewFinding::new(
            FindingCode::MissingSource,
            node_ids,
            edge_keys,
            vec!["field=source_files".to_owned()],
            QUESTION_MISSING_SOURCE.to_owned(),
        )),
        ValidationIssueKind::MissingDescription => Some(ReviewFinding::new(
            FindingCode::MissingDescription,
            node_ids,
            edge_keys,
            vec!["field=description".to_owned()],
            QUESTION_MISSING_DESCRIPTION.to_owned(),
        )),
        ValidationIssueKind::MissingKeyFacts => Some(ReviewFinding::new(
            FindingCode::MissingFacts,
            node_ids,
            edge_keys,
            vec!["field=key_facts".to_owned()],
            QUESTION_MISSING_FACTS.to_owned(),
        )),
        // Dangling endpoints are reported by the dedicated reference scan and
        // the deep source-file scan is never enabled for a review.
        ValidationIssueKind::MissingEdgeSource
        | ValidationIssueKind::MissingEdgeTarget
        | ValidationIssueKind::MissingSourceFile => None,
        _ if issue.severity == ValidationSeverity::Error => Some(ReviewFinding::new(
            FindingCode::SchemaViolation,
            node_ids,
            edge_keys,
            vec![format!("validator: {}", issue.message)],
            QUESTION_SCHEMA.to_owned(),
        )),
        _ => None,
    }
}

fn schema_violation_finding(violation: &SchemaViolation) -> ReviewFinding {
    let entity_id = violation.entity_id.clone().unwrap_or_default();
    let (node_ids, edge_keys) = if violation.entity_type.as_deref() == Some("edge") {
        match edge_parts(&entity_id) {
            Some((source, relation, target)) => (
                vec![source.to_owned(), target.to_owned()],
                vec![format!("{source}|{relation}|{target}")],
            ),
            None => (Vec::new(), Vec::new()),
        }
    } else {
        (vec![entity_id], Vec::new())
    };

    ReviewFinding::new(
        FindingCode::SchemaViolation,
        node_ids,
        edge_keys,
        vec![format!("schema: {}", violation.message)],
        QUESTION_SCHEMA.to_owned(),
    )
}

fn edge_parts(edge_key: &str) -> Option<(&str, &str, &str)> {
    let mut parts = edge_key.split_whitespace();
    let source = parts.next()?;
    let relation = parts.next()?;
    let target = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some((source, relation, target))
}

fn collect_reference_findings(
    graph: &GraphFile,
    internal: &BTreeSet<&str>,
    findings: &mut Vec<ReviewFinding>,
) {
    let known: BTreeSet<&str> = graph.nodes.iter().map(|node| node.id.as_str()).collect();

    for edge in &graph.edges {
        let edge_key = format!("{}|{}|{}", edge.source_id, edge.relation, edge.target_id);
        let subjects = vec![edge.source_id.clone(), edge.target_id.clone()];
        if touches_internal(internal, &subjects) {
            continue;
        }
        if !known.contains(edge.source_id.as_str()) {
            findings.push(ReviewFinding::new(
                FindingCode::InvalidReference,
                subjects.clone(),
                vec![edge_key.clone()],
                vec![format!("edge.source_id={} is not a node", edge.source_id)],
                QUESTION_INVALID_REFERENCE.to_owned(),
            ));
        }
        if !known.contains(edge.target_id.as_str()) {
            findings.push(ReviewFinding::new(
                FindingCode::InvalidReference,
                subjects,
                vec![edge_key],
                vec![format!("edge.target_id={} is not a node", edge.target_id)],
                QUESTION_INVALID_REFERENCE.to_owned(),
            ));
        }
    }

    for note in &graph.notes {
        if !internal.contains(note.node_id.as_str()) && !known.contains(note.node_id.as_str()) {
            findings.push(ReviewFinding::new(
                FindingCode::InvalidReference,
                vec![note.node_id.clone()],
                Vec::new(),
                vec![
                    format!("note.id={}", note.id),
                    format!("note.node_id={} is not a node", note.node_id),
                ],
                format!(
                    "Should note {} be attached to an existing node or removed?",
                    note.id
                ),
            ));
        }
    }
}

fn collect_temporal_findings(
    graph: &GraphFile,
    as_of: &str,
    internal: &BTreeSet<&str>,
    findings: &mut Vec<ReviewFinding>,
) {
    for node in &graph.nodes {
        if internal.contains(node.id.as_str()) {
            continue;
        }
        collect_validity_findings(
            vec![node.id.clone()],
            Vec::new(),
            &node.properties.valid_from,
            &node.properties.valid_to,
            as_of,
            findings,
        );
    }
    for edge in &graph.edges {
        let subjects = vec![edge.source_id.clone(), edge.target_id.clone()];
        if touches_internal(internal, &subjects) {
            continue;
        }
        collect_validity_findings(
            subjects,
            vec![format!(
                "{}|{}|{}",
                edge.source_id, edge.relation, edge.target_id
            )],
            &edge.properties.valid_from,
            &edge.properties.valid_to,
            as_of,
            findings,
        );
    }
}

fn collect_validity_findings(
    node_ids: Vec<String>,
    edge_keys: Vec<String>,
    valid_from: &str,
    valid_to: &str,
    as_of: &str,
    findings: &mut Vec<ReviewFinding>,
) {
    let from = parse_validity("valid_from", valid_from, &node_ids, &edge_keys, findings);
    let to = parse_validity("valid_to", valid_to, &node_ids, &edge_keys, findings);

    if let (Some(from), Some(to)) = (&from, &to) {
        if from > to {
            findings.push(ReviewFinding::new(
                FindingCode::InvalidValidityRange,
                node_ids.clone(),
                edge_keys.clone(),
                vec![
                    format!("valid_from={valid_from}"),
                    format!("valid_to={valid_to}"),
                    "valid_from > valid_to".to_owned(),
                ],
                QUESTION_INVALID_RANGE.to_owned(),
            ));
            // Do not also claim expiry for a range that is itself invalid.
            return;
        }
    }

    if let Some(normalized_to) = to {
        if normalized_to.as_str() < as_of {
            findings.push(ReviewFinding::new(
                FindingCode::ExpiredValidity,
                node_ids,
                edge_keys,
                vec![format!("valid_to={valid_to}"), format!("as_of={as_of}")],
                format!("Is this record still valid after {valid_to}?"),
            ));
        }
    }
}

fn parse_validity(
    field: &str,
    raw: &str,
    node_ids: &[String],
    edge_keys: &[String],
    findings: &mut Vec<ReviewFinding>,
) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    match normalize_validity_timestamp(raw) {
        Some(normalized) => Some(normalized),
        None => {
            findings.push(ReviewFinding::new(
                FindingCode::InvalidValidityRange,
                node_ids.to_vec(),
                edge_keys.to_vec(),
                vec![
                    format!("field={field}"),
                    format!("value={raw}"),
                    format!("{field} is not a valid date"),
                ],
                QUESTION_INVALID_RANGE.to_owned(),
            ));
            None
        }
    }
}

fn collect_quality_findings(
    graph: &GraphFile,
    internal: &BTreeSet<&str>,
    findings: &mut Vec<ReviewFinding>,
) {
    for candidate in duplicate_candidates(graph, &[], false, DUPLICATE_THRESHOLD) {
        let subjects = vec![candidate.left_id.clone(), candidate.right_id.clone()];
        if touches_internal(internal, &subjects) {
            continue;
        }
        findings.push(ReviewFinding::new(
            FindingCode::DuplicateCandidate,
            subjects,
            Vec::new(),
            vec![
                format!("similarity={:.2}", candidate.similarity),
                format!("node_type={}", candidate.node_type),
                format!("names={} <> {}", candidate.left_name, candidate.right_name),
            ],
            format!(
                "Are {} and {} distinct concepts?",
                candidate.left_id, candidate.right_id
            ),
        ));
    }

    let gaps = edge_gaps(graph, &[], None);
    for node in gaps.datastore_missing_stored_in {
        if internal.contains(node.id.as_str()) {
            continue;
        }
        findings.push(ReviewFinding::new(
            FindingCode::EdgeGap,
            vec![node.id.clone()],
            Vec::new(),
            vec![
                format!("node_type={}", node.node_type),
                "expected_relation=STORED_IN".to_owned(),
                "observed=no incoming STORED_IN edge".to_owned(),
            ],
            format!("Where should {} be stored?", node.id),
        ));
    }
    for node in gaps.process_missing_incoming {
        if internal.contains(node.id.as_str()) {
            continue;
        }
        findings.push(ReviewFinding::new(
            FindingCode::EdgeGap,
            vec![node.id.clone()],
            Vec::new(),
            vec![
                format!("node_type={}", node.node_type),
                "observed=no incoming edge".to_owned(),
            ],
            format!("Which component or process triggers {}?", node.id),
        ));
    }
}

/// Sort, deduplicate, count and truncate raw findings.
///
/// Counts and the total describe every finding before the limit is applied.
pub fn build_report(
    graph: &GraphFile,
    as_of: &str,
    limit: usize,
    findings: Vec<ReviewFinding>,
) -> ReviewReport {
    let mut findings = findings;
    findings.sort_by(|left, right| left.sort_key().cmp(&right.sort_key()));
    findings.dedup_by(|left, right| left.dedup_key() == right.dedup_key());

    let mut counts_by_code = BTreeMap::new();
    for finding in &findings {
        *counts_by_code
            .entry(finding.code.as_str().to_owned())
            .or_insert(0) += 1;
    }

    let total_findings = findings.len();
    findings.truncate(limit);

    ReviewReport {
        graph: graph.metadata.name.clone(),
        as_of: as_of.to_owned(),
        total_findings,
        shown: findings.len(),
        counts_by_code,
        findings,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FindingCode, ReviewFinding, Severity, build_report, validate_as_of, validate_limit,
    };
    use crate::graph::GraphFile;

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

    fn complete_node(id: &str) -> crate::graph::Node {
        crate::graph::Node {
            id: id.to_owned(),
            r#type: "Concept".to_owned(),
            name: id.to_owned(),
            properties: crate::graph::NodeProperties {
                description: "described".to_owned(),
                key_facts: vec!["fact".to_owned()],
                provenance: "U".to_owned(),
                ..crate::graph::NodeProperties::default()
            },
            source_files: vec!["DOC docs/note.md".to_owned()],
        }
    }

    fn connect(graph: &mut GraphFile, source: &str, relation: &str, target: &str) {
        graph.edges.push(crate::graph::Edge {
            source_id: source.to_owned(),
            relation: relation.to_owned(),
            target_id: target.to_owned(),
            properties: Default::default(),
        });
    }

    fn codes(report: &super::ReviewReport) -> Vec<&str> {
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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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
        graph.notes.push(crate::graph::Note {
            id: "note:orphan".to_owned(),
            node_id: "concept:missing".to_owned(),
            ..crate::graph::Note::default()
        });

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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

        let report = super::review_graph(&graph, "2026-06-01T00:00:00Z", 50, None).expect("review");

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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

        let expired_findings: Vec<&super::ReviewFinding> = report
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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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
        graph.nodes.push(crate::graph::Node {
            id: "^:graph_info".to_owned(),
            r#type: "^".to_owned(),
            name: "Graph Metadata".to_owned(),
            properties: crate::graph::NodeProperties::default(),
            source_files: Vec::new(),
        });
        let mut feature = complete_node("feature:alpha");
        feature.r#type = "Feature".to_owned();
        feature.properties.description.clear();
        feature.properties.key_facts.clear();
        graph.nodes.push(feature);
        graph.nodes.push(complete_node("concept:beta"));
        connect(&mut graph, "feature:alpha", "HAS", "concept:beta");

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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

        let report = super::review_graph(&graph, "2026-05-01T00:00:00Z", 50, None).expect("review");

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
}
