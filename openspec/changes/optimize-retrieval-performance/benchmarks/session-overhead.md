# Warm session overhead measurements (task 10.7)

Harness: `examples/measure_session.rs` (release build, same host M1 arm64).
One `SearchSession` per graph; warm-up builds the lazy BM25 index once.
30 iterations per scenario; p50/p95 over samples; page bytes = serialized
`SearchResponse`. Process peak RSS via `/usr/bin/time -l` over the full run
(loads all three graphs sequentially, so it is an upper bound, not per-size).

## Latency (ms) and page bytes

| scenario | 1k p50/p95 | 10k p50/p95 | 20k p50/p95 | page bytes (20k) |
|---|---|---|---|---|
| single-query bm25 | 1.58 / 1.67 | 21.35 / 21.69 | 49.98 / 51.59 | 4943 |
| offset page (offset=50) | ~same | 21.40 / 21.80 | 49.91 / 53.34 | 4947 |
| mode fuzzy | — | 133.2 / 134.4 | 270.5 / 271.1 | 4943 |
| filter include_features | — | 26.20 / 27.09 | 60.26 / 61.55 | 4943 |
| explain None | 1.58 / 1.67 | 21.43 / 22.00 | 49.72 / 50.28 | 4943 |
| explain Summary | 2.29 / 2.49 | 22.12 / 22.72 | 50.46 / 51.36 | 32194 |
| explain Full (page) | 2.28 / 2.47 | 22.15 / 22.64 | 50.65 / 60.52 | 31994 |
| selected-hit explain | 0.008 / 0.010 | 0.008 / 0.009 | 0.009 / 0.010 | — |

Process peak RSS (all sizes in one process, 20k graph retained): ≈ 194 MB;
peak memory footprint ≈ 169 MB.

## No-reevaluation / bounded-evidence proof

- Counters (unit tests, task 10.6): across ten sequential searches with
  mode/filter changes on one snapshot, `FindContext` builds during searches
  = 0 (snapshot context reused) and BM25 index builds = 1.
- Each `search` performs exactly one evaluation per query
  (`evaluation_counter` in output tests); paging/filtering operate on the
  already-evaluated rows.
- `explain_hit` (selected-hit) does not call the scorer: it reads the hit's
  own node/notes via snapshot indices — ≈ 0.009 ms at every size, i.e. no
  graph-wide evidence scan. Evidence is capped at 20 items.
- Explain Summary/Full add ≈ 1 ms and grow the page from ~4.9 KB to ~32 KB
  (bounded by `limit` hits, 50 here); storage scales with page size, not
  graph size.
- Fuzzy mode cost (≈270 ms at 20k) is the inherent nucleo matcher cost,
  identical for cold/warm sessions; it is not session overhead.

Raw output captured in the change session log (2026-12-09, M1 arm64).
