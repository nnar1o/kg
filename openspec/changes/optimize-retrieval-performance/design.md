## Baseline

Use benches/large_graph.rs, cli_e2e.rs, persistence.rs, src/output.rs FindQueryContext/evaluate_find/score_bm25_raw/score_hybrid_raw/render_neighbor_layers, src/index.rs Bm25Index, src/text_norm.rs, src/storage.rs and app/graph_node_edge.rs. Before edits capture baseline using a clean worktree of sprint 9 HEAD and same-machine release build, fixed graph generator with 1k/10k/20k nodes, fixed degree/notes/queries and both file/redb backends. Record hardware, Rust, commit, workload, warm/cold definition, samples, median and p95 (raw samples >=30 for CLI/MCP), peak RSS where measurable and output bytes. Use Criterion same machine for in-process compare. No claims comparing different machines or fast debug vs release.

## Optimization plan (measure each)

1. Build ID lookup/adjacency and normalized query context once per loaded snapshot per multi-query find; borrow graph records where safe, avoid cloning whole nodes and rebuilding neighbor vectors for each query. Preserve canonical tie-break and existing score math.
2. Profile BM25 posting, neighbor score and candidate expansion; precompute reusable query-term stats and cache per-node neighbor scores inside one evaluation. Avoid repeated graph.node_by_id linear lookups and repeated tokenization. Keep exact indexed vs uncached scores/IDs; use snapshot fingerprint from sprint 7. No lossy candidate pruning.
3. Render only shown results; avoid full graph scans per returned node; cap neighbor output with existing semantics and preserve full/compact/JSON differences. Fix repeated graph serialization/index rebuild only if profiling identifies it. Do not rewrite redb layout or add a new cache service.
4. MCP process may reuse a bounded single snapshot context/index per graph identity+fingerprint if profiling shows repeated loading dominates. Verify current primary fingerprint each request, invalidate on external mutation, bound memory (one cached snapshot per server or explicit documented cap), no stale cache. If not worthwhile, document no caching rather than adding unnecessary state.

## Acceptance

Hard deterministic gates: existing golden metrics/false positives, canonical IDs/order/score parity (float tolerance only where preexisting contract uses float), multi-query one evaluation per query, snapshot race tests, output format/limit and unchanged primary graph. Add operation-count instrumentation in tests: one context build per multi-query request and no linear graph scan per candidate lookup. Target at least 30% reduction of same-host median indexed 20k BM25 benchmark and adaptive render, and no >10% median regression on unchanged find/get/mutation workflows. These are reviewable measured targets, not flaky CI timing assertions; if missed, show profile, changes and explicit remaining bottleneck; do not mark performance task complete without meeting target or documented user approval of revised target. Run benchmark at 20k and verify scaling 1k/10k/20k. No change to retrieval ranking to hit timing.

## Ownership

Profile first; independent index/scoring and render stories only after agreeing snapshot context interface. One integration owner for output.rs and app call sites. Record separate before/after per optimization; revert changes that do not help or harm correctness.
