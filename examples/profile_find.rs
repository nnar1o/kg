//! Scoped timing harness for retrieval hot paths (manual profiling aid).
//!
//! Usage: cargo run --release --example profile_find -- <graph.json> <mode> <iters>
//! Modes: fuzzy | bm25-indexed | bm25-uncached | render | hybrid
use std::time::Instant;

use kg::output::{self, FindMode};
use kg::{Bm25Index, GraphFile};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let mode = args.get(2).map(String::as_str).unwrap_or("bm25-indexed");
    let iters: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);

    let raw = std::fs::read_to_string(path).expect("read graph");
    let t0 = Instant::now();
    let graph: GraphFile = serde_json::from_str(&raw).expect("parse graph");
    eprintln!("parse: {:?} ({} nodes)", t0.elapsed(), graph.nodes.len());

    let queries = ["cache", "storage index", "concept:node19999"];
    let index = Bm25Index::build(&graph);
    let find_mode = match mode {
        "fuzzy" => FindMode::Fuzzy,
        "bm25-uncached" => FindMode::Bm25,
        "hybrid" => FindMode::Hybrid,
        _ => FindMode::Bm25,
    };
    let use_index = mode != "bm25-uncached" && mode != "fuzzy";

    if mode == "render" {
        let evaluations: Vec<_> = queries
            .iter()
            .map(|q| {
                output::evaluate_find(
                    &graph,
                    q,
                    50,
                    true,
                    false,
                    FindMode::Bm25,
                    Some(&index),
                    None,
                )
            })
            .collect();
        let t = Instant::now();
        let mut total = 0usize;
        for _ in 0..iters {
            let s = output::render_find_adaptive_evaluations(&graph, &evaluations, None, false);
            total += s.len();
        }
        eprintln!(
            "render_find_adaptive x{iters}: {:?} per iter, bytes={total}",
            t.elapsed() / iters as u32
        );
        return;
    }

    let t = Instant::now();
    let mut total = 0usize;
    for _ in 0..iters {
        total += output::count_find_results_with_index(
            &graph,
            &queries.iter().map(|q| q.to_string()).collect::<Vec<_>>(),
            50,
            true,
            false,
            find_mode,
            if use_index { Some(&index) } else { None },
        );
    }
    eprintln!(
        "{mode} count_find(3 queries) x{iters}: {:?} per iter, total={total}",
        t.elapsed() / iters as u32
    );
}
