//! Sprint-016 agent-retrieval corpus oracle (task 1.1 freeze + 1.2/1.4 gates).
//!
//! Frozen synthetic corpus under tests/fixtures/agent-retrieval/ (generated
//! by gen.py BEFORE any Agent-mode tuning). This file validates the manifest
//! hashes/counts, recomputes the pre-tuning ranked baseline for parity, and
//! (once MatchMode::Agent exists) gates the agent profile on the hard
//! targets from the design: hit@5 at least 0.90, exact top1 = 1.0, zero
//! negative hits, no duplicates, micro returned precision at least 0.80,
//! multi recall@5 at least 0.80. Metrics mirror src/retrieval_eval.rs
//! binary definitions (dedup by first occurrence, top-k slice, DCG over
//! log2(rank+1), IDCG over min(k, expected count)); micro precision and
//! P@5 (denominator k) are reported separately per the design.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use kg::graph::{Edge, GraphFile, Node, NodeProperties, Note};
use kg::search::{
    MatchMode, MatchReason, QuerySpec, ScoreOrigin, SearchOptions, SearchPage, SearchRequest,
    SearchSession,
};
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

type EvalResult = (
    Metrics,
    BTreeMap<String, Vec<String>>,
    BTreeMap<String, Vec<String>>,
);

fn evaluate(session: &mut SearchSession, mode: MatchMode) -> EvalResult {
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

// ---------- Agent profile: corpus gates + inline semantics (task 1.2) ----------

#[test]
fn agent_corpus_meets_hard_gates() {
    let mut s = session();
    let (m, _ret, _neg) = evaluate(&mut s, MatchMode::Agent);
    let n = m.cases as f64;
    let hit_rate = m.hits_any as f64 / n;
    let micro = if m.returned_total > 0 {
        m.found_total as f64 / m.returned_total as f64
    } else {
        0.0
    };
    let multi_recall = if m.multi_expected > 0 {
        m.multi_found as f64 / m.multi_expected as f64
    } else {
        0.0
    };
    eprintln!(
        "agent corpus: hit@5={hit_rate:.4} exact_top1={}/{} micro={micro:.4} p@5={:.4} \
         multi_recall={multi_recall:.4} mrr={:.4} ndcg={:.4} found={} returned={} neg_hits={} dup={}",
        m.exact_hits,
        m.exact_cases,
        m.precision_sum / n,
        m.mrr_sum / n,
        m.ndcg_sum / n,
        m.found_total,
        m.returned_total,
        m.negative_hits,
        m.duplicate_returns,
    );
    assert!(hit_rate >= 0.90, "positive hit@5 {hit_rate} < 0.90");
    assert_eq!(m.exact_hits, m.exact_cases, "exact top1 must be 1.0");
    assert_eq!(m.negative_hits, 0, "negative cases must return zero hits");
    assert_eq!(m.duplicate_returns, 0, "no duplicate returned ids");
    assert!(micro >= 0.80, "micro returned precision {micro} < 0.80");
    assert!(multi_recall >= 0.80, "multi recall@5 {multi_recall} < 0.80");
}

fn inode(id: &str, name: &str, desc: &str) -> Node {
    Node {
        id: id.to_owned(),
        r#type: "Concept".to_owned(),
        name: name.to_owned(),
        properties: NodeProperties {
            description: desc.to_owned(),
            ..Default::default()
        },
        source_files: Vec::new(),
    }
}

fn ifact(mut node: Node, fact: &str) -> Node {
    node.properties.key_facts.push(fact.to_owned());
    node
}

fn run_page(g: &GraphFile, query: &str, options: SearchOptions, offset: usize) -> SearchPage {
    let mut session = SearchSession::from_graph(PathBuf::from("agent-oracle.kg"), g.clone());
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: query.to_owned(),
            offset,
        }],
        options,
    };
    session.search(&request).expect("search").pages.remove(0)
}

fn agent_opts(limit: usize, include_features: bool) -> SearchOptions {
    SearchOptions {
        match_mode: MatchMode::Agent,
        limit,
        include_features,
        ..Default::default()
    }
}

fn page_ids(page: &SearchPage) -> Vec<String> {
    page.hits.iter().map(|hit| hit.id.clone()).collect()
}

#[test]
fn agent_exact_name_tier_precedes_direct_repeats() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        inode("concept:mangrove_exact", "Mangrove", "mangrove ecology"),
        inode(
            "concept:mangrove_repeats",
            "Mangrove Repeats",
            "mangrove mangrove mangrove mangrove dense study",
        ),
    ];
    let page = run_page(&g, "Mangrove", agent_opts(50, true), 0);
    assert_eq!(
        page_ids(&page),
        ["concept:mangrove_exact", "concept:mangrove_repeats"]
    );
    assert_eq!(
        page.hits[0].match_reason,
        Some(MatchReason::ExactNameOrAlias)
    );
    assert_eq!(page.hits[1].match_reason, Some(MatchReason::DirectAll));
    assert_eq!(page.matched_total, 2);
}

#[test]
fn agent_canonical_id_returns_only_that_candidate() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        inode("concept:invoice_retry", "Invoice Retry Worker", "retries"),
        ifact(
            inode("concept:ledger_sync", "Ledger Sync", "nightly"),
            "mirrors concept:invoice_retry nightly",
        ),
    ];
    for query in ["concept:invoice_retry", "K:invoice_retry"] {
        let page = run_page(&g, query, agent_opts(50, true), 0);
        assert_eq!(page_ids(&page), ["concept:invoice_retry"], "query {query}");
        assert_eq!(page.hits[0].match_reason, Some(MatchReason::ExactId));
        assert_eq!(page.hits[0].score, Some(1000));
        assert_eq!(page.hits[0].origin, Some(ScoreOrigin::ExactId));
    }
}

#[test]
fn agent_unknown_canonical_id_has_no_fuzzy_rescue() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![inode(
        "concept:invoice_retry",
        "Invoice Retry Worker",
        "retries",
    )];
    for query in [
        "concept:does_not_exist_xyz",
        "K:does_not_exist_xyz",
        "concept:Invoice_Retry",
    ] {
        let page = run_page(&g, query, agent_opts(50, true), 0);
        assert!(page.hits.is_empty(), "query {query} must return no hits");
        assert_eq!(page.matched_total, 0);
    }
}

#[test]
fn agent_ambiguous_normalized_id_is_a_conflict_error() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        inode("concept:alpha", "Alpha One", "first"),
        inode("concept:alpha", "Alpha Two", "second"),
    ];
    let mut session = SearchSession::from_graph(PathBuf::from("o.kg"), g);
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: "K:alpha".to_owned(),
            offset: 0,
        }],
        options: agent_opts(50, true),
    };
    assert!(
        session.search(&request).is_err(),
        "ambiguous id must conflict"
    );
}

#[test]
fn agent_no_meaningful_groups_returns_no_hits_not_browse() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![inode("concept:a", "Alpha", "alpha beta")];
    for query in ["the and of", "i oraz lub", "", "   "] {
        let page = run_page(&g, query, agent_opts(50, true), 0);
        assert!(page.hits.is_empty(), "query {query:?} must return no hits");
        assert_eq!(page.matched_total, 0, "query {query:?}");
    }
}

#[test]
fn agent_neighbor_only_terms_do_not_qualify() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        inode("concept:a", "Source A", "solstice harbor logistics"),
        inode("concept:b", "Source B", "monsoon kettle logistics"),
        inode("concept:hub", "Hub", "logistics overview"),
    ];
    g.edges = vec![
        Edge {
            source_id: "concept:a".to_owned(),
            target_id: "concept:hub".to_owned(),
            relation: "USES".to_owned(),
            properties: Default::default(),
        },
        Edge {
            source_id: "concept:b".to_owned(),
            target_id: "concept:hub".to_owned(),
            relation: "USES".to_owned(),
            properties: Default::default(),
        },
    ];
    let page = run_page(&g, "solstice monsoon", agent_opts(50, true), 0);
    assert!(
        page.hits.is_empty(),
        "split neighbor terms must not qualify"
    );
    let page = run_page(&g, "solstice harbor", agent_opts(50, true), 0);
    assert_eq!(page_ids(&page), ["concept:a"]);
}

#[test]
fn agent_direct_all_spans_description_facts_and_notes() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        ifact(
            inode("concept:a", "Audit", "zebra stripe audit"),
            "quokka ledger entry",
        ),
        inode("concept:b", "Partial", "zebra quokka summary"),
    ];
    g.notes = vec![Note {
        id: "note:a".to_owned(),
        node_id: "concept:a".to_owned(),
        body: "vexed details recorded".to_owned(),
        tags: vec!["audit".to_owned()],
        ..Default::default()
    }];
    let page = run_page(&g, "zebra quokka vexed", agent_opts(50, true), 0);
    assert_eq!(page_ids(&page), ["concept:a"]);
    assert_eq!(page.hits[0].match_reason, Some(MatchReason::DirectAll));
}

#[test]
fn agent_feature_visibility_follows_include_features() {
    let mut g = GraphFile::new("o");
    let mut feature = inode("feature:csv", "CSV Export", "csv spreadsheet");
    feature.r#type = "Feature".to_owned();
    g.nodes = vec![feature, inode("bug:crash", "Export Crash", "export crash")];
    let hidden = run_page(&g, "CSV Export", agent_opts(50, false), 0);
    assert!(!page_ids(&hidden).contains(&"feature:csv".to_owned()));
    let shown = run_page(&g, "CSV Export", agent_opts(50, true), 0);
    assert_eq!(page_ids(&shown)[0], "feature:csv");
    assert_eq!(
        shown.hits[0].match_reason,
        Some(MatchReason::ExactNameOrAlias)
    );
}

#[test]
fn agent_equal_names_tie_break_and_stable_paging() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        inode("concept:shared_b", "Shared Cache", "cache layer beta"),
        inode("concept:shared_a", "Shared Cache", "cache layer alpha"),
    ];
    let p0 = run_page(&g, "Shared Cache", agent_opts(1, true), 0);
    let p1 = run_page(&g, "Shared Cache", agent_opts(1, true), 1);
    assert_eq!(p0.hits.len(), 1);
    assert_eq!(p1.hits.len(), 1);
    assert_ne!(p0.hits[0].id, p1.hits[0].id, "pages must be disjoint");
    let mut union = page_ids(&p0);
    union.extend(page_ids(&p1));
    union.sort();
    assert_eq!(union, ["concept:shared_a", "concept:shared_b"]);
    assert_eq!(p0.total, 2);
    assert_eq!(p0.returned, 1);
    // Repeat is deterministic.
    let p0_again = run_page(&g, "Shared Cache", agent_opts(1, true), 0);
    assert_eq!(p0.hits[0].id, p0_again.hits[0].id);
}

#[test]
fn agent_scores_are_the_shared_scores_not_tier_recomputed() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        inode("concept:a", "HTTP 401 Unauthorized", ""),
        inode("concept:b", "HTTP 403 Forbidden", ""),
        inode("concept:c", "Error 401", ""),
    ];
    let agent = run_page(&g, "HTTP 401", agent_opts(50, true), 0);
    assert_eq!(page_ids(&agent), ["concept:a"]);
    let all = run_page(
        &g,
        "HTTP 401",
        SearchOptions {
            match_mode: MatchMode::All,
            limit: 50,
            ..Default::default()
        },
        0,
    );
    assert_eq!(agent.hits[0].score, all.hits[0].score);
    assert_eq!(agent.hits[0].origin, all.hits[0].origin);

    // Rule-only numeric: BM25 drops numeric terms, strict rule admits with 0.
    let mut g2 = GraphFile::new("o");
    g2.nodes = vec![
        inode("concept:a", "Error 401", ""),
        inode("concept:b", "Error 403", ""),
    ];
    let mut opts = agent_opts(50, true);
    opts.mode = kg::output::FindMode::Bm25;
    let page = run_page(&g2, "401", opts, 0);
    assert_eq!(page_ids(&page), ["concept:a"]);
    assert_eq!(page.hits[0].score, Some(0));
    assert_eq!(page.hits[0].origin, Some(ScoreOrigin::RuleOnly));
    assert_eq!(page.hits[0].match_reason, Some(MatchReason::DirectAll));
}

#[test]
fn agent_technical_atoms_match_whole_only() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![
        ifact(inode("bug:a", "Bug A", ""), "BUG-431"),
        ifact(inode("bug:b", "Bug B", ""), "BUG-432"),
        ifact(inode("bug:c", "Bug C", ""), "BUG-4310"),
    ];
    let page = run_page(&g, "BUG-431", agent_opts(50, true), 0);
    assert_eq!(page_ids(&page), ["bug:a"]);
    let page = run_page(&g, "BUG-4311", agent_opts(50, true), 0);
    assert!(page.hits.is_empty());
}

#[test]
fn agent_partial_name_tokens_do_not_match() {
    let mut g = GraphFile::new("o");
    g.nodes = vec![inode("concept:a", "Invoice Retry Worker", "retries")];
    // Substring/prefix of a name token is not a whole-name or whole-atom match.
    let page = run_page(&g, "Retry Work", agent_opts(50, true), 0);
    assert!(page.hits.is_empty(), "partial tokens fused must not match");
    // But the whole name still matches in the exact tier.
    let page = run_page(&g, "Invoice Retry Worker", agent_opts(50, true), 0);
    assert_eq!(page_ids(&page), ["concept:a"]);
    assert_eq!(
        page.hits[0].match_reason,
        Some(MatchReason::ExactNameOrAlias)
    );
}
