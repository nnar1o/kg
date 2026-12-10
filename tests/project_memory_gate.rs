//! Deterministic offline gate for the project-memory corpora (task 11.6).
//! Re-runs the frozen baseline for every corpus/mode at k=5 and enforces:
//! hit@5>=0.80, MRR>=0.65, no >0.02 MRR/nDCG degradation vs manifest,
//! no more no-match false positives than baseline, exact-ID top-1,
//! category/minimum coverage, and manifest FNV-1a fixture hashes.

mod common;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use common::{exec_ok, temp_workspace, test_graph_root};
use serde_json::Value;

const MANIFEST: &str = include_str!("fixtures/project-memory/manifest.json");
const CORPORA: [&str; 3] = ["architecture", "debugging", "decisions"];
const MODES: [&str; 3] = ["fuzzy", "bm25", "hybrid"];

fn corpus_dir(c: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/project-memory")
        .join(c)
}
fn fnv1a(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}
fn load(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).expect("read")).expect("json")
}

#[test]
fn frozen_fixtures_match_manifest_hashes_and_minimums() {
    let manifest: Value = serde_json::from_str(MANIFEST).expect("manifest");
    let mut kind_totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut multi = 0usize;
    for c in CORPORA {
        let d = corpus_dir(c);
        for f in ["graph.json", "golden.json"] {
            let want = manifest["corpora"][c]["hashes"][f].as_str().expect("hash");
            assert_eq!(
                fnv1a(&std::fs::read(d.join(f)).expect("read")),
                want,
                "{c}/{f} hash drift"
            );
        }
        let g = load(&d.join("graph.json"));
        let gold = load(&d.join("golden.json"));
        let ids: HashSet<&str> = g["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter_map(|n| n["id"].as_str())
            .collect();
        assert!(ids.len() >= 50, "{c} nodes {}", ids.len());
        assert!(
            g["edges"].as_array().map(|e| e.len()).unwrap_or(0) >= 30,
            "{c} edges"
        );
        assert!(
            g["notes"].as_array().map(|e| e.len()).unwrap_or(0) >= 10,
            "{c} notes"
        );
        let aliases: usize = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| {
                n["properties"]["alias"]
                    .as_array()
                    .map(|a| a.len())
                    .unwrap_or(0)
            })
            .sum();
        assert!(aliases >= 10, "{c} aliases {aliases}");
        let cases = gold["cases"].as_array().expect("cases");
        assert!(cases.len() >= 20, "{c} cases {}", cases.len());
        assert!(
            gold["no_match"].as_array().map(|e| e.len()).unwrap_or(0) >= 5,
            "{c} negatives"
        );
        let case_ids: HashSet<&str> = cases.iter().filter_map(|x| x["id"].as_str()).collect();
        assert_eq!(case_ids.len(), cases.len(), "{c} duplicate case ids");
        for case in cases {
            *kind_totals
                .entry(case["kind"].as_str().unwrap_or("?").to_owned())
                .or_default() += 1;
            let exp = case["expected"].as_array().expect("expected");
            assert!(!exp.is_empty(), "{c}/{} empty expected", case["id"]);
            if case["kind"] == "multi" || exp.len() > 1 {
                multi += 1;
            }
            for e in exp {
                assert!(
                    ids.contains(e.as_str().unwrap()),
                    "{c} unknown expected {e}"
                );
            }
        }
    }
    let req = [
        ("exact", 5),
        ("fact", 5),
        ("note", 5),
        ("relationship", 5),
        ("temporal", 5),
    ];
    for (k, n) in req {
        assert!(
            kind_totals.get(k).copied().unwrap_or(0) >= n,
            "kind {k} < {n}: {kind_totals:?}"
        );
    }
    assert!(
        kind_totals.get("alias").unwrap_or(&0) + kind_totals.get("typo").unwrap_or(&0) >= 5,
        "alias/typo {kind_totals:?}"
    );
    assert!(multi >= 10, "multi-relevant {multi} < 10");
}

fn baseline(cwd: &Path, graph: &str, golden: &Path, mode: &str) -> Value {
    let out = exec_ok(
        &[
            "kg",
            graph,
            "baseline",
            "--golden",
            golden.to_str().unwrap(),
            "--mode",
            mode,
            "--find-limit",
            "5",
            "--json",
        ],
        cwd,
    );
    serde_json::from_str(&out).expect("baseline json")
}

#[test]
fn per_mode_corpus_thresholds_and_no_degradation() {
    let manifest: Value = serde_json::from_str(MANIFEST).expect("manifest");
    // aggregate degradation computed across all corpora per mode vs frozen values
    let mut agg: BTreeMap<(String, String), (f64, f64, usize)> = BTreeMap::new();
    for c in CORPORA {
        let d = corpus_dir(c);
        let g = load(&d.join("graph.json"));
        let name = g["metadata"]["name"].as_str().unwrap().to_owned();
        let dir = temp_workspace();
        let root = test_graph_root(dir.path());
        std::fs::create_dir_all(&root).unwrap();
        std::fs::copy(d.join("graph.json"), root.join(format!("{name}.json"))).unwrap();
        for mode in MODES {
            let key = format!("{mode}@k=5");
            let frozen = &manifest["corpora"][c]["baseline"][key];
            let rep = baseline(dir.path(), &name, &d.join("golden.json"), mode);
            let got = &rep["golden"];
            let (hit, mrr) = (
                got["hit_rate"].as_f64().unwrap(),
                got["mrr"].as_f64().unwrap(),
            );
            assert!(hit >= 0.80, "{c}/{mode} hit@5 {hit} < 0.80");
            assert!(mrr >= 0.65, "{c}/{mode} MRR {mrr} < 0.65");
            let fp = got["false_positives"].as_u64().unwrap();
            let ffp = frozen["false_positives"].as_u64().unwrap();
            assert!(
                fp <= ffp,
                "{c}/{mode} false_positives {fp} > baseline {ffp}"
            );
            // Improvements over the frozen pre-tuning baseline are allowed
            // (e.g. the 11.6 exact-ID separation fix); degradation is not.
            for f in ["hit_rate", "mrr", "ndcg_at_k"] {
                let (a, b) = (got[f].as_f64().unwrap(), frozen[f].as_f64().unwrap());
                assert!(a >= b - 0.02, "{c}/{mode} {f} degraded {a} vs frozen {b}");
            }
            let e = agg.entry((mode.to_owned(), "mrr".into())).or_default();
            e.0 += mrr;
            e.1 += frozen["mrr"].as_f64().unwrap();
            e.2 += 1;
            let e = agg.entry((mode.to_owned(), "ndcg".into())).or_default();
            e.0 += got["ndcg_at_k"].as_f64().unwrap();
            e.1 += frozen["ndcg_at_k"].as_f64().unwrap();
            e.2 += 1;
        }
    }
    for ((mode, metric), (cur, frozen, n)) in &agg {
        assert!(
            frozen / *n as f64 - cur / *n as f64 <= 0.02,
            "{mode} aggregate {metric} degraded >0.02"
        );
    }
}

#[test]
fn exact_id_cases_hit_top1() {
    for c in CORPORA {
        let d = corpus_dir(c);
        let g = load(&d.join("graph.json"));
        let gold = load(&d.join("golden.json"));
        let name = g["metadata"]["name"].as_str().unwrap().to_owned();
        let dir = temp_workspace();
        let root = test_graph_root(dir.path());
        std::fs::create_dir_all(&root).unwrap();
        std::fs::copy(d.join("graph.json"), root.join(format!("{name}.json"))).unwrap();
        for case in gold["cases"].as_array().unwrap() {
            if case["kind"] != "exact" {
                continue;
            }
            let out = exec_ok(
                &[
                    "kg",
                    "graph",
                    &name,
                    "node",
                    "find",
                    case["query"].as_str().unwrap(),
                    "--mode",
                    "hybrid",
                    "--json",
                ],
                dir.path(),
            );
            let doc: Value = serde_json::from_str(&out).expect("find json");
            let nodes = doc["queries"][0]["nodes"].as_array().expect("nodes");
            assert!(!nodes.is_empty(), "{c}/{} no hits", case["id"]);
            let first = nodes[0]["node"]["id"].as_str().unwrap();
            let exp: Vec<&str> = case["expected"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|v| v.as_str())
                .collect();
            assert!(
                exp.contains(&first),
                "{c}/{} exact top1 {first} not in {exp:?}",
                case["id"]
            );
        }
    }
}
