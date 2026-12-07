## 1. Metrics and fixture baseline (parallel with profiling)

- [x] 1.1 Write golden fixtures with fixed IDs and expected results, separate no-match checks. Capture existing ranking and benchmark baseline before optimization. Add unit metric tests: expected A/B with k=3 and only A returned yields nDCG 1/(1+1/log2(3)), zero hits, duplicates, k=1, invalid k and empty case set.
- [x] 1.2 Refactor eval_golden_set in lib.rs into pure functions plus production typed search caller. Add fixture metadata and report metrics/false positives; maintain baseline CLI compatibility where possible. Run cargo test --test baseline.

## 2. Query execution and index (independent module ownership; integrate with 1)

- [x] 2.1 Refactor execute_node find and output/find_render to evaluate once per query. Add instrumentation test proving one evaluation for each query, including multiple queries and JSON/compact/full output. Preserve total vs shown counts and access diagnostics.
- [ ] 2.2 Improve index.rs posting lookup and deterministic ordering; add indexed vs uncached parity tests, tie tests and repeated-process stability. Do not add a different ranking formula without documented comparison.
- [ ] 2.3 Measure save/rebuild cost; implement safe reuse for unchanged indexed content or lazy rebuild; retain fingerprint validation and failure fallback from sprint 2. If changed-term incremental indexing is selected, compare to clean rebuild after add, modify, remove and import; otherwise document why deferred.

## 3. Benchmarks and gate

- [ ] 3.1 Extend benches/large_graph.rs, cli_e2e.rs and persistence.rs with reproducible sizes, seed and separate warm/cold paths, capture baseline and candidate on same host. Record time and output bytes; investigate material regressions without hiding failures.
- [ ] 3.2 Run cargo test --test graph_query, --test baseline, --test mcp_integration; run cargo bench --no-run and focused Criterion benches. Record quality comparison, performance evidence, known limits and Unreleased note. Common gate and OpenSpec validation.
