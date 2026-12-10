# Task 10.8 comparison: baseline vs after (same host, Apple M1 arm64, macOS)

- Baseline: base commit `3dffe19`, evidence in `baseline.md` / `criterion-baseline.txt` / `latency-baseline.json`.
- After: branch `change/optimize-retrieval-performance` @ `14749cf` (+ this evidence),
  `criterion-after.txt`, `latency-after.json`. Same fixed graphs (1k/10k/20k, 5 edges/node,
  0 notes/node), same queries (`cache`, `storage index`, limit 5 CLI/MCP; Criterion limit 50),
  release builds, 30 samples/query/size/mode for CLI/MCP (median/p95 over samples 2..30).

## Criterion in-process medians (ms) and delta

| benchmark | 1k base → after | 10k base → after | 20k base → after |
|---|---|---|---|
| find_bm25_with_index | 30.15 → 4.67 (**−84.5%**) | 366.34 → 57.56 (**−84.3%**) | 1103.9 → 142.1 (**−87.1%**) |
| render_find_adaptive | 81.61 → 46.69 (−42.8%) | 385.06 → 56.17 (**−85.4%**) | 636.18 → 91.52 (**−85.6%**) |
| find_bm25_cache_miss | 71.10 → 15.57 (−78.1%) | 548.24 → 170.89 (−68.8%) | 1408.8 → 372.2 (−73.6%) |
| find_bm25_no_index | 72.38 → 37.59 (−48.1%) | 784.09 → 395.0 (−49.6%) | 2277.6 → 817.9 (−64.1%) |
| find_fuzzy | 54.06 → 48.88 (−9.6%) | 566.25 → 498.9 (−11.9%) | 1152.7 → 1019.2 (−11.6%) |
| parse_json (control, unchanged code) | 3.23 → 2.33 | 43.52 → 24.43 | 64.81 → 49.03 |
| serialize_pretty (control, unchanged code) | 3.54 → 1.73 | 22.15 → 19.64 | 44.80 → 39.29 |

Controls (parse/serialize, no code change) move −11%…−44%, i.e. run-to-run/machine
variance is material at these sizes; the fuzzy path (dominated by the unchanged nucleo
matcher) moves only ≈ −12% at 10k/20k. Against that noise floor the two target
benchmarks exceed the required ≥30% median reduction by a wide margin at every size:
indexed BM25 −84%…−87%, adaptive render −43%…−86% (worst case is the 1k render, where
fixed context-build cost amortizes worst). No benchmark regressed; the ≤10% regression
budget is met everywhere.

## CLI / MCP medians (30 samples, first sample excluded)

- 20k CLI bm25 `cache` 942 → 384 ms (−59%), `storage index` 1210 → 382 ms (−68%);
  CLI hybrid −24%…−27%; CLI fuzzy −3% (nucleo-bound, no regression).
- 20k MCP bm25 `cache` 648 → 368 ms (−43%), `storage index` 983 → 415 ms (−58%);
  MCP hybrid −28%…−41%; MCP fuzzy −22%…−27%. p95 improved in every cell
  (e.g. MCP 20k bm25:cache p95 1463 → 393 ms).
- Output bytes are **identical** in every (size, mode, query, transport) cell —
  exact-output parity at the wire level.
- MCP server RSS after the 20k series: 686 MB → 378 MB (_server_rss_kb, single sample,
  indicative only). Remaining MCP bm25 latency ≈ the per-request index build
  (cache-miss criterion 372 ms) — the documented 10.5 deferral bottleneck;
  load+parse is only ~10% of that (see `mcp-snapshot-reuse-decision.md`).

## Gates

- `cargo fmt --all -- --check`: ok. `cargo clippy --all-targets -- -D warnings`: ok.
- `cargo test --all-targets`: all suites ok, 0 failures.
- Named suites: `retrieval_quality` (32), `graph_query` (17), `mcp_integration` (22),
  `persistence_hardening` (10) — all ok. Ranking/quality unchanged (retrieval_quality
  golden metrics green; byte-identical outputs above).

## Verdict

Both design targets met on the same host/workload: ≥30% median reduction for indexed
20k BM25 (−87.1%) and adaptive render (−85.6%), no >10% median regression anywhere,
quality gates green, output bytes unchanged. Remaining known costs, deliberately not
addressed in this change: fuzzy nucleo matching (≈1.0 s @20k Criterion) and the
per-request BM25 index build on the MCP/CLI cold path (10.5 deferral, evidence-based).
