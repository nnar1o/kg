//! Warm SearchSession overhead measurement (task 10.7).
//!
//! Opens one session per graph size, then times warm searches:
//! single-query, offset/filter/mode changes, explain levels, selected-hit
//! explanation. Reports p50/p95 latency and serialized page bytes.
//! Counters (context/index builds, evaluations) are asserted in unit tests;
//! here we show they stay flat across warm iterations by construction
//! (snapshot context + lazy index built once).

use std::path::PathBuf;
use std::time::Instant;

use kg::graph::GraphFile;
use kg::output::FindMode;
use kg::search::{ExplainLevel, MatchMode, QuerySpec, SearchOptions, SearchRequest, SearchSession};

fn pct(samples: &mut [f64], p: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let idx = ((samples.len() as f64) * p).ceil() as usize;
    samples[idx.saturating_sub(1).min(samples.len() - 1)]
}

fn run_size(path: &str, iters: usize) {
    let bytes = std::fs::read(path).expect("read graph");
    let graph: GraphFile = serde_json::from_slice(&bytes).expect("parse graph");
    let nodes = graph.nodes.len();
    let mut session = SearchSession::from_graph(PathBuf::from(path), graph);

    let base = SearchOptions {
        mode: FindMode::Bm25,
        match_mode: MatchMode::Ranked,
        limit: 50,
        explain: ExplainLevel::None,
        ..Default::default()
    };
    let mk = |text: &str, offset: usize, opts: SearchOptions| SearchRequest {
        queries: vec![QuerySpec {
            text: text.to_owned(),
            offset,
        }],
        options: opts.clone(),
    };

    // Warm-up (builds lazy BM25 index once).
    let _ = session
        .search(&mk("cache", 0, base.clone()))
        .expect("warmup");

    let mut measure = |label: &str, make_req: &mut dyn FnMut() -> SearchRequest| {
        let mut samples = Vec::with_capacity(iters);
        let mut page_bytes = Vec::with_capacity(iters);
        for _ in 0..iters {
            let req = make_req();
            let t0 = Instant::now();
            let resp = session.search(&req).expect("search");
            let dt = t0.elapsed().as_secs_f64() * 1000.0;
            samples.push(dt);
            page_bytes.push(serde_json::to_vec(&resp).map(|b| b.len()).unwrap_or(0));
        }
        let p50 = pct(&mut samples.clone(), 0.50);
        let p95 = pct(&mut samples.clone(), 0.95);
        let avg_bytes = page_bytes.iter().sum::<usize>() as f64 / page_bytes.len() as f64;
        println!(
            "{label:34} n={nodes:6} p50={p50:8.2}ms p95={p95:8.2}ms page_bytes={avg_bytes:.0}"
        );
    };

    println!("--- {path} ({nodes} nodes) ---");
    measure("single-query bm25", &mut || mk("cache", 0, base.clone()));
    measure("offset page", &mut || mk("cache", 50, base.clone()));
    measure("mode fuzzy", &mut || {
        let mut o = base.clone();
        o.mode = FindMode::Fuzzy;
        mk("cache", 0, o)
    });
    measure("filter include_features", &mut || {
        let mut o = base.clone();
        o.include_features = true;
        mk("cache", 0, o)
    });

    let mut explain_none = base.clone();
    explain_none.explain = ExplainLevel::None;
    measure("explain none", &mut || mk("cache", 0, explain_none.clone()));
    let mut explain_summary = base.clone();
    explain_summary.explain = ExplainLevel::Summary;
    measure("explain summary", &mut || {
        mk("cache", 0, explain_summary.clone())
    });
    let mut explain_full = base.clone();
    explain_full.explain = ExplainLevel::Full;
    measure("explain full (page)", &mut || {
        mk("cache", 0, explain_full.clone())
    });

    // Selected-hit explanation overhead (bounded evidence, no graph scan).
    let page = {
        let resp = session.search(&mk("cache", 0, base.clone())).expect("page");
        resp.pages[0].clone()
    };
    if let Some(hit) = page.hits.first() {
        let target = hit.id.clone();
        let mut samples = Vec::with_capacity(iters);
        for _ in 0..iters {
            let t0 = Instant::now();
            let _ = session.explain_hit(&page, &target).expect("explain");
            samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let p50 = pct(&mut samples.clone(), 0.50);
        let p95 = pct(&mut samples.clone(), 0.95);
        println!(
            "{:34} n={nodes:6} p50={p50:8.3}ms p95={p95:8.3}ms page_bytes=-",
            "selected-hit explain"
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let iters: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30);
    let dir = "/private/var/folders/8m/v7rl017n5vl4m1zlppgmdk8h0000gn/T/opencode/kg-perf/graphs";
    for name in ["g1000.json", "g10000.json", "g20000.json"] {
        let path = format!("{dir}/{name}");
        if PathBuf::from(&path).exists() {
            run_size(&path, iters);
        } else {
            eprintln!("skip missing {path}");
        }
    }
}
