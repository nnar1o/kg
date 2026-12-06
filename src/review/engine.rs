//! Collection of review findings from validation and quality signals.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;

use crate::analysis::{duplicate_candidates, edge_gaps};
use crate::graph::GraphFile;
use crate::schema::{GraphSchema, SchemaViolation};
use crate::time_util::normalize_validity_timestamp;
use crate::validate::{
    ValidationIssue, ValidationIssueKind, ValidationSeverity, is_generated_node_type,
    validate_graph,
};

use super::{
    FindingCode, ReviewFinding, ReviewReport, build_report, validate_as_of, validate_limit,
};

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
