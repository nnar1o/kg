//! Deterministic, evidence-based knowledge review.
//!
//! The review is a read-only aggregation layer over existing validation and
//! quality signals. It never rewrites the graph, guesses semantic
//! contradictions or calls an external service.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use serde::Serialize;

use crate::graph::GraphFile;
use crate::validate::is_valid_iso_utc_timestamp;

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
