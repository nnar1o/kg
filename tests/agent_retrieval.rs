//! Sprint-016 agent-retrieval corpus oracle (task 1.1 freeze + 1.2/1.4 gates).
//!
//! Frozen synthetic corpus under tests/fixtures/agent-retrieval/ (generated
//! by gen.py BEFORE any Agent-mode tuning). This file validates the manifest
//! hashes/counts, recomputes the pre-tuning ranked baseline for parity, and
//! (once MatchMode::Agent exists) gates the agent profile on the hard
//! targets from the design: hit@5 >= 0.90, exact top1 = 1.0, zero negative
//! hits, no duplicates, micro returned precision >= 0.80, multi recall@5
//! >= 0.80. Metrics mirror src/retrieval_eval.rs binary definitions
//! (dedup by first occurrence, top-k slice, DCG 1/log2(rank+1), IDCG over
//! min(k, |expected|)); micro precision and P@5 (denominator k) are reported
//! separately per the design.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use kg::graph::GraphFile;
use kg::search::{MatchMode, QuerySpec, SearchOptions, SearchRequest, SearchSession};
use serde_json::Value;

const DIR: &str = "tests/fixtures/agent-retrieval";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(DIR)
}

fn fnv1a(bytes: &[u8]) -> String {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        h ^= u64::from(*byte);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    format!("{h:016x}")
}

fn load_json(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(root().join(name)).expect(name)).expect("json")
}

fn session() -> SearchSession {
    let path = root().join("graph-noisy.json");
    let graph = GraphFile::load(&path).expect("load noisy graph");
    SearchSession::from_graph(path, graph)
}

fn run_ids(session: &mut SearchSession, query: &str, mode: MatchMode) -> Vec<String> {
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: query.to_owned(),
            offset: 0,
        }],
        options: SearchOptions {
            match_mode: mode,
            limit: 5,
            include_features: true,
            ..Default::default()
        },
    };
    let page = session.search(&request).expect("search").pages.remove(0);
    page.hits.iter().map(|hit| hit.id.clone()).collect()
}

#[derive(Default)]
struct Metrics {
    cases: usize,
    hits_any: usize,
    top1_hits: usize,
    exact_cases: usize,
    exact_hits: usize,
    mrr_sum: f64,
    ndcg_sum: f64,
    precision_sum: f64,
    found_total: usize,
    returned_total: usize,
    multi_cases: usize,
    multi_expected: usize,
    multi_found: usize,
    multi_recall_sum: f64,
    duplicate_returns: usize,
    negative_hits: usize,
    negative_fp_cases: usize,
}

fn evaluate(
    session: &mut SearchSession,
    mode: MatchMode,
) -> (
    Metrics,
    BTreeMap<String, Vec<String>>,
    BTreeMap<String, Vec<String>>,
) {
    let cases = load_json("cases.json");
    let k = cases["k"].as_u64().expect("k") as usize;
    let mut m = Metrics::default();
    let mut returned_map = BTreeMap::new();
    for case in cases["cases"].as_array().expect("cases") {
        m.cases += 1;
        let ids = run_ids(session, case["query"].as_str().expect("query"), mode);
        returned_map.insert(case["id"].as_str().expect("id").to_owned(), ids.clone());
        let expected: Vec<&str> = case["expected"]
            .as_array()
            .expect("expected")
            .iter()
            .map(|v| v.as_str().expect("expected id"))
            .collect();
        let exp_set: HashSet<&str> = expected.iter().copied().collect();
        let mut seen = HashSet::new();
        let mut uniq: Vec<&str> = Vec::new();
        for id in &ids {
            if seen.insert(id.as_str()) {
                uniq.push(id.as_str());
            } else {
                m.duplicate_returns += 1;
            }
        }
        let topk: Vec<&&str> = uniq.iter().take(k).collect();
        let found = topk.iter().filter(|id| exp_set.contains(**id)).count();
        m.found_total += found;
        m.returned_total += topk.len();
        m.precision_sum += found as f64 / k as f64;
        let mut first_rank = None;
        let mut dcg = 0.0;
        for (idx, id) in topk.iter().enumerate() {
            if exp_set.contains(**id) {
                let rank = idx + 1;
                dcg += 1.0 / ((rank as f64) + 1.0).log2();
                if first_rank.is_none() {
                    first_rank = Some(rank);
                }
            }
        }
        let ideal = k.min(exp_set.len());
        let idcg: f64 = (1..=ideal).map(|r| 1.0 / ((r as f64) + 1.0).log2()).sum();
        if let Some(rank) = first_rank {
            m.hits_any += 1;
            m.mrr_sum += 1.0 / rank as f64;
            if rank == 1 {
                m.top1_hits += 1;
            }
        }
        m.ndcg_sum += if idcg > 0.0 { dcg / idcg } else { 0.0 };
        if case["exact_top1"].as_bool().unwrap_or(false) {
            m.exact_cases += 1;
            if first_rank == Some(1) {
                m.exact_hits += 1;
            }
        }
        if expected.len() > 1 {
            m.multi_cases += 1;
            m.multi_expected += expected.len();
            m.multi_found += found;
            m.multi_recall_sum += found as f64 / expected.len() as f64;
        }
    }
    let mut neg_map = BTreeMap::new();
    for case in cases["no_match"].as_array().expect("no_match") {
        let ids = run_ids(session, case["query"].as_str().expect("query"), mode);
        if !ids.is_empty() {
            m.negative_fp_cases += 1;
            m.negative_hits += ids.len();
        }
        neg_map.insert(case["id"].as_str().expect("id").to_owned(), ids);
    }
    (m, returned_map, neg_map)
}

fn round6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

fn approx(got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1.5e-6,
        "metric mismatch: got {got} want {want}"
    );
}

#[test]
fn manifest_hashes_and_counts_match_frozen_fixture() {
    let manifest = load_json("manifest.json");
    for (fname, want) in manifest["files"].as_object().expect("files") {
        let got = fnv1a(&std::fs::read(root().join(fname)).expect(fname));
        assert_eq!(got, want.as_str().expect("hash"), "hash drift for {fname}");
    }
    let cases = load_json("cases.json");
    let positives = cases["cases"].as_array().expect("cases").len();
    let negatives = cases["no_match"].as_array().expect("no_match").len();
    assert!(positives >= 30, "need >=30 positives, got {positives}");
    assert!(negatives >= 15, "need >=15 negatives, got {negatives}");
    assert_eq!(cases["k"].as_u64(), Some(5));
    let distractors = manifest["distractors"].as_u64().expect("distractors");
    assert!(
        distractors >= 2000,
        "need >=2000 distractors, got {distractors}"
    );
    assert_eq!(
        manifest["positive_cases"].as_u64().expect("pos"),
        positives as u64
    );
    assert_eq!(
        manifest["negative_cases"].as_u64().expect("neg"),
        negatives as u64
    );

    // Case ids unique; expected ids exist in the noisy graph; multi kinds present.
    let graph = GraphFile::load(&root().join("graph-noisy.json")).expect("graph");
    let graph_ids: HashSet<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut seen = HashSet::new();
    for case in cases["cases"].as_array().expect("cases") {
        assert!(
            seen.insert(case["id"].as_str().expect("id")),
            "duplicate case id"
        );
        for exp in case["expected"].as_array().expect("expected") {
            assert!(
                graph_ids.contains(exp.as_str().expect("expected id")),
                "expected id missing from graph: {exp}"
            );
        }
    }
    for case in cases["no_match"].as_array().expect("no_match") {
        assert!(
            seen.insert(case["id"].as_str().expect("id")),
            "duplicate case id"
        );
    }
}

#[test]
fn ranked_baseline_parity_with_frozen_pre_tuning_metrics() {
    let baseline = load_json("baseline-ranked.json");
    let mut s = session();
    let (m, returned, neg) = evaluate(&mut s, MatchMode::Ranked);
    let n = m.cases as f64;
    assert_eq!(m.cases, baseline["cases"].as_u64().expect("cases") as usize);
    assert_eq!(
        m.hits_any,
        baseline["hits_any"].as_u64().expect("hits") as usize
    );
    assert_eq!(
        m.top1_hits,
        baseline["top1_hits"].as_u64().expect("top1") as usize
    );
    assert_eq!(
        m.exact_cases,
        baseline["exact_top1_cases"].as_u64().expect("exact cases") as usize
    );
    assert_eq!(
        m.exact_hits,
        baseline["exact_top1_hits"].as_u64().expect("exact hits") as usize
    );
    assert_eq!(
        m.found_total,
        baseline["found_total"].as_u64().expect("found") as usize
    );
    assert_eq!(
        m.returned_total,
        baseline["returned_total"].as_u64().expect("returned") as usize
    );
    assert_eq!(
        m.multi_cases,
        baseline["multi_cases"].as_u64().expect("multi") as usize
    );
    assert_eq!(
        m.multi_expected,
        baseline["multi_expected_total"]
            .as_u64()
            .expect("multi exp") as usize
    );
    assert_eq!(
        m.multi_found,
        baseline["multi_found"].as_u64().expect("multi found") as usize
    );
    assert_eq!(
        m.negative_hits,
        baseline["negative_hits"].as_u64().expect("neg hits") as usize
    );
    assert_eq!(
        m.negative_fp_cases,
        baseline["negative_false_positive_cases"]
            .as_u64()
            .expect("neg fp") as usize
    );
    assert_eq!(
        m.duplicate_returns,
        baseline["duplicate_returns"].as_u64().expect("dup") as usize
    );
    approx(
        round6(m.hits_any as f64 / n),
        baseline["hit_rate"].as_f64().expect("hit_rate"),
    );
    approx(
        round6(m.top1_hits as f64 / n),
        baseline["top1_rate"].as_f64().expect("top1_rate"),
    );
    approx(
        round6(m.mrr_sum / n),
        baseline["mrr"].as_f64().expect("mrr"),
    );
    approx(
        round6(m.ndcg_sum / n),
        baseline["ndcg_at_k"].as_f64().expect("ndcg"),
    );
    approx(
        round6(m.precision_sum / n),
        baseline["precision_at_k_mean"].as_f64().expect("p@k"),
    );
    approx(
        round6(if m.returned_total > 0 {
            m.found_total as f64 / m.returned_total as f64
        } else {
            0.0
        }),
        baseline["micro_precision"].as_f64().expect("micro"),
    );
    approx(
        round6(if m.multi_expected > 0 {
            m.multi_found as f64 / m.multi_expected as f64
        } else {
            0.0
        }),
        baseline["multi_recall_micro"]
            .as_f64()
            .expect("multi recall"),
    );
    // Exact ranked parity: frozen returned id lists must reproduce exactly.
    for (key, ids) in &returned {
        let want: Vec<String> = baseline["returned"][key]
            .as_array()
            .expect("baseline returned")
            .iter()
            .map(|v| v.as_str().expect("id").to_owned())
            .collect();
        assert_eq!(ids, &want, "ranked parity drift for case {key}");
    }
    for (key, ids) in &neg {
        let want: Vec<String> = baseline["no_match_returned"][key]
            .as_array()
            .expect("baseline no_match")
            .iter()
            .map(|v| v.as_str().expect("id").to_owned())
            .collect();
        assert_eq!(ids, &want, "ranked parity drift for negative {key}");
    }
}
