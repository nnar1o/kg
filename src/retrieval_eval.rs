//! Golden-set retrieval evaluation.
//!
//! Metric functions here are pure: they take the ranked ids a production search
//! produced and compute reproducible quality numbers. No ranking logic lives in
//! this module, so the evaluation cannot drift from the retrieval it measures.

use std::collections::HashSet;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// Reported when a golden file is a bare array without metadata.
pub(crate) const LEGACY_FIXTURE_VERSION: &str = "legacy-array/v0";

/// One positive golden case: a query and the ids known to be relevant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GoldenCase {
    pub(crate) id: String,
    pub(crate) query: String,
    pub(crate) expected: Vec<String>,
}

impl GoldenCase {
    /// No-match cases keep their expected set explicitly empty.
    fn no_match(id: String, query: String) -> Self {
        Self {
            id,
            query,
            expected: Vec::new(),
        }
    }
}

/// Parsed golden fixture: metadata, positive cases and separate no-match checks.
#[derive(Debug, Clone)]
pub(crate) struct GoldenFixture {
    pub(crate) fixture_version: String,
    pub(crate) graph: Option<String>,
    pub(crate) mode: Option<String>,
    pub(crate) k: Option<usize>,
    pub(crate) cases: Vec<GoldenCase>,
    pub(crate) no_match: Vec<GoldenCase>,
}

impl GoldenFixture {
    pub(crate) fn parse(raw: &str) -> Result<Self> {
        let file: RawFile = serde_json::from_str(raw)
            .map_err(|error| anyhow::anyhow!("invalid golden set JSON: {error}"))?;

        let fixture = match file {
            RawFile::Legacy(cases) => Self {
                fixture_version: LEGACY_FIXTURE_VERSION.to_owned(),
                graph: None,
                mode: None,
                k: None,
                cases: build_cases(cases, "case")?,
                no_match: Vec::new(),
            },
            RawFile::Structured(raw) => Self {
                fixture_version: raw
                    .fixture_version
                    .unwrap_or_else(|| LEGACY_FIXTURE_VERSION.to_owned()),
                graph: raw.graph,
                mode: raw.mode,
                k: raw.k,
                cases: build_cases(raw.cases, "case")?,
                no_match: build_cases(raw.no_match, "no-match")?,
            },
        };
        fixture.validate()?;
        Ok(fixture)
    }

    fn validate(&self) -> Result<()> {
        if self.k == Some(0) {
            bail!("golden set k must be at least 1");
        }
        let mut seen = HashSet::new();
        for case in self.cases.iter().chain(self.no_match.iter()) {
            if !seen.insert(case.id.as_str()) {
                bail!("duplicate golden case id: {}", case.id);
            }
        }
        for case in &self.no_match {
            if !case.expected.is_empty() {
                bail!("no-match case {} must not declare expected ids", case.id);
            }
        }
        Ok(())
    }
}

fn build_cases(raw: Vec<RawCase>, prefix: &str) -> Result<Vec<GoldenCase>> {
    let mut cases = Vec::with_capacity(raw.len());
    for (index, raw) in raw.into_iter().enumerate() {
        let id = raw.id.unwrap_or_else(|| format!("{prefix}-{index}"));
        if prefix == "no-match" {
            cases.push(GoldenCase::no_match(id, raw.query));
            continue;
        }
        if raw.expected.is_empty() {
            bail!("golden case {id} has an empty expected set");
        }
        cases.push(GoldenCase {
            id,
            query: raw.query,
            expected: raw.expected,
        });
    }
    Ok(cases)
}

#[derive(Debug, Deserialize)]
struct RawCase {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    kind: Option<String>,
    query: String,
    #[serde(default)]
    expected: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawStructured {
    #[serde(default)]
    fixture_version: Option<String>,
    #[serde(default)]
    graph: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    k: Option<usize>,
    #[serde(default)]
    cases: Vec<RawCase>,
    #[serde(default)]
    no_match: Vec<RawCase>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawFile {
    Legacy(Vec<RawCase>),
    Structured(RawStructured),
}

/// Metrics for one evaluated ranking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CaseMetrics {
    /// 1-based rank of the first expected id, if any was retrieved.
    pub(crate) first_rank: Option<usize>,
    pub(crate) ndcg: f64,
    pub(crate) duplicate_returns: usize,
}

/// Compute metrics for one case from the ranked ids a search returned.
///
/// `k` must be at least 1 and `expected` must be non-empty; both are contracts
/// of a positive golden case and violations are reported instead of silently
/// scoring 0. Returned ids are deduplicated by first occurrence before metrics.
pub(crate) fn evaluate_case(
    returned: &[String],
    expected: &[String],
    k: usize,
) -> Result<CaseMetrics> {
    if k == 0 {
        bail!("k must be at least 1");
    }
    if expected.is_empty() {
        bail!("expected ids must not be empty");
    }

    let mut unique_returned: Vec<&str> = Vec::with_capacity(returned.len());
    let mut seen_returned: HashSet<&str> = HashSet::new();
    let mut duplicate_returns = 0usize;
    for id in returned {
        if seen_returned.insert(id.as_str()) {
            unique_returned.push(id.as_str());
        } else {
            duplicate_returns += 1;
        }
    }

    let mut unique_expected: HashSet<&str> = HashSet::new();
    for id in expected {
        unique_expected.insert(id.as_str());
    }

    let top_k = unique_returned.iter().take(k);
    let mut dcg = 0.0;
    let mut first_rank = None;
    for (index, id) in top_k.enumerate() {
        if unique_expected.contains(id) {
            let rank = index + 1;
            dcg += 1.0 / ((rank as f64) + 1.0).log2();
            first_rank.get_or_insert(rank);
        }
    }

    let ideal_hits = k.min(unique_expected.len());
    let mut idcg = 0.0;
    for rank in 1..=ideal_hits {
        idcg += 1.0 / ((rank as f64) + 1.0).log2();
    }

    Ok(CaseMetrics {
        first_rank,
        ndcg: if idcg > 0.0 { dcg / idcg } else { 0.0 },
        duplicate_returns,
    })
}

/// Aggregate golden-set metrics reported by the baseline command.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct GoldenSetReport {
    pub(crate) fixture_version: String,
    pub(crate) mode: String,
    pub(crate) k: usize,
    /// False when the fixture declares no positive cases; metrics are then unset.
    pub(crate) evaluated: bool,
    pub(crate) cases: usize,
    pub(crate) hits_any: usize,
    pub(crate) top1_hits: usize,
    pub(crate) hit_rate: f64,
    pub(crate) top1_rate: f64,
    pub(crate) mrr: f64,
    pub(crate) ndcg_at_k: f64,
    pub(crate) no_match_cases: usize,
    pub(crate) false_positives: usize,
    pub(crate) false_positive_rate: f64,
    pub(crate) duplicate_returns: usize,
}

/// Aggregate case metrics; an empty positive set is an explicit no-evaluation.
pub(crate) fn aggregate(
    fixture_version: &str,
    mode: &str,
    k: usize,
    cases: &[CaseMetrics],
    no_match_cases: usize,
    false_positives: usize,
    duplicate_returns: usize,
) -> GoldenSetReport {
    let total = cases.len();
    let hits_any = cases
        .iter()
        .filter(|case| case.first_rank.is_some())
        .count();
    let top1_hits = cases
        .iter()
        .filter(|case| case.first_rank == Some(1))
        .count();
    let mrr_sum: f64 = cases
        .iter()
        .map(|case| case.first_rank.map_or(0.0, |rank| 1.0 / rank as f64))
        .sum();
    let ndcg_sum: f64 = cases.iter().map(|case| case.ndcg).sum();

    GoldenSetReport {
        fixture_version: fixture_version.to_owned(),
        mode: mode.to_owned(),
        k,
        evaluated: total > 0,
        cases: total,
        hits_any,
        top1_hits,
        hit_rate: if total > 0 {
            hits_any as f64 / total as f64
        } else {
            0.0
        },
        top1_rate: if total > 0 {
            top1_hits as f64 / total as f64
        } else {
            0.0
        },
        mrr: if total > 0 {
            mrr_sum / total as f64
        } else {
            0.0
        },
        ndcg_at_k: if total > 0 {
            ndcg_sum / total as f64
        } else {
            0.0
        },
        no_match_cases,
        false_positives,
        false_positive_rate: if no_match_cases > 0 {
            false_positives as f64 / no_match_cases as f64
        } else {
            0.0
        },
        duplicate_returns,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn expected_ndcg_for_missing_ideal_hit() -> f64 {
        1.0 / (1.0 + 1.0 / 3.0f64.log2())
    }

    #[test]
    fn ndcg_uses_ideal_count_of_unique_expected_ids() {
        let metrics = evaluate_case(&ids(&["A"]), &ids(&["A", "B"]), 3).expect("metrics");

        assert_eq!(metrics.first_rank, Some(1));
        assert!(
            (metrics.ndcg - expected_ndcg_for_missing_ideal_hit()).abs() < 1e-12,
            "nDCG was {}",
            metrics.ndcg
        );
    }

    #[test]
    fn zero_hits_score_zero() {
        let metrics = evaluate_case(&ids(&["C", "D"]), &ids(&["A"]), 3).expect("metrics");

        assert_eq!(metrics.first_rank, None);
        assert_eq!(metrics.ndcg, 0.0);
    }

    #[test]
    fn duplicate_returned_ids_are_counted_and_deduplicated() {
        let metrics = evaluate_case(&ids(&["A", "A", "B"]), &ids(&["B"]), 3).expect("metrics");

        assert_eq!(metrics.duplicate_returns, 1);
        assert_eq!(metrics.first_rank, Some(2));
        // One ideal hit: DCG at rank 2 over IDCG at rank 1.
        assert!((metrics.ndcg - 1.0 / 3.0f64.log2()).abs() < 1e-12);
    }

    #[test]
    fn duplicate_expected_ids_do_not_inflate_the_ideal_count() {
        let metrics = evaluate_case(&ids(&["A"]), &ids(&["A", "A"]), 3).expect("metrics");

        assert!((metrics.ndcg - 1.0).abs() < 1e-12);
    }

    #[test]
    fn k_one_only_counts_the_first_rank() {
        let metrics = evaluate_case(&ids(&["B", "A"]), &ids(&["A"]), 1).expect("metrics");

        assert_eq!(metrics.first_rank, None);
        assert_eq!(metrics.ndcg, 0.0);
    }

    #[test]
    fn invalid_k_is_rejected() {
        let error = evaluate_case(&ids(&["A"]), &ids(&["A"]), 0).expect_err("k=0 rejected");

        assert!(error.to_string().contains("k must be at least 1"));
    }

    #[test]
    fn empty_expected_is_rejected() {
        let error = evaluate_case(&ids(&["A"]), &[], 3).expect_err("empty expected rejected");

        assert!(error.to_string().contains("expected ids must not be empty"));
    }

    #[test]
    fn empty_case_set_is_no_evaluation() {
        let report = aggregate("fixture/v1", "bm25", 5, &[], 0, 0, 0);

        assert!(!report.evaluated);
        assert_eq!(report.cases, 0);
        assert_eq!(report.hit_rate, 0.0);
        assert_eq!(report.ndcg_at_k, 0.0);
    }

    #[test]
    fn aggregate_reports_false_positives_separately() {
        let metrics = evaluate_case(&ids(&["A"]), &ids(&["A"]), 5).expect("metrics");
        let report = aggregate("fixture/v1", "fuzzy", 5, &[metrics], 2, 1, 0);

        assert!(report.evaluated);
        assert_eq!(report.cases, 1);
        assert_eq!(report.hit_rate, 1.0);
        assert_eq!(report.no_match_cases, 2);
        assert_eq!(report.false_positives, 1);
        assert!((report.false_positive_rate - 0.5).abs() < 1e-12);
    }

    #[test]
    fn parses_legacy_array_fixtures() {
        let fixture =
            GoldenFixture::parse(r#"[{"query": "lodowka", "expected": ["concept:refrigerator"]}]"#)
                .expect("legacy fixture");

        assert_eq!(fixture.fixture_version, LEGACY_FIXTURE_VERSION);
        assert_eq!(fixture.cases.len(), 1);
        assert!(fixture.no_match.is_empty());
    }

    #[test]
    fn parses_structured_fixtures_with_no_match_checks() {
        let fixture = GoldenFixture::parse(
            r#"{
                "fixture_version": "retrieval-golden/v1",
                "mode": "bm25",
                "k": 5,
                "cases": [{"id": "exact", "query": "lodowka", "expected": ["concept:refrigerator"]}],
                "no_match": [{"id": "unrelated", "query": "blockchain"}]
            }"#,
        )
        .expect("structured fixture");

        assert_eq!(fixture.fixture_version, "retrieval-golden/v1");
        assert_eq!(fixture.mode.as_deref(), Some("bm25"));
        assert_eq!(fixture.k, Some(5));
        assert_eq!(fixture.cases[0].id, "exact");
        assert_eq!(fixture.no_match[0].id, "unrelated");
        assert!(fixture.no_match[0].expected.is_empty());
    }

    #[test]
    fn rejects_empty_expected_in_a_file() {
        let error = GoldenFixture::parse(r#"[{"query": "nothing", "expected": []}]"#)
            .expect_err("empty expected rejected");

        assert!(error.to_string().contains("empty expected"));
    }

    #[test]
    fn rejects_invalid_fixture_k() {
        let error = GoldenFixture::parse(r#"{"k": 0, "cases": []}"#).expect_err("k=0 rejected");

        assert!(error.to_string().contains("k must be at least 1"));
    }

    #[test]
    fn rejects_duplicate_case_ids() {
        let error = GoldenFixture::parse(
            r#"{
                "cases": [{"id": "dup", "query": "a", "expected": ["x"]}],
                "no_match": [{"id": "dup", "query": "b"}]
            }"#,
        )
        .expect_err("duplicate ids rejected");

        assert!(error.to_string().contains("duplicate golden case id"));
    }
}
