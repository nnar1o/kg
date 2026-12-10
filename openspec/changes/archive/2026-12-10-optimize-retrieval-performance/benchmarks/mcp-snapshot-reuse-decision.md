# Task 10.5 decision: defer bounded MCP snapshot reuse

## Trigger condition (design.md point 4)

Implement bounded verified snapshot reuse in the MCP server only if
profiling shows repeated graph loading **dominates** request latency;
otherwise document no caching rather than adding unnecessary state.

## Measured evidence (same host, 20k graph, 42 MB JSON)

- Criterion `parse_json` median at 20k ≈ 64.8 ms; `serialize_pretty` ≈ 44.8 ms.
- MCP warm medians at 20k: fuzzy `cache` 505 ms, bm25 `cache` 648 ms,
  hybrid `storage index` 1609 ms.
- Graph read+parse is therefore ≈ 65 ms of a 505–1609 ms warm request,
  i.e. **~4–13 %** of latency. Evaluation and rendering dominate
  (scoped timing: fuzzy evaluation ≈ 1.14 s / 3 queries, render ≈ 524 ms /
  3 evaluations before optimization).
- Warm MCP medians track CLI medians because the server reloads per
  request, but the reload itself is a minor fraction; cold first-request
  times ≈ warm medians at every size, confirming there is no large
  cold-load penalty to amortize.

## Decision

**Defer.** Bounded snapshot reuse would address at most ~13 % of warm
latency while adding fingerprint-invalidation complexity and a stale-read
risk surface (external mutation between requests), and it would retain a
full snapshot in the long-lived server (observed server RSS ≈ 670 MB
after the 20k series from repeated loading; a retained snapshot would
keep that footprint resident).

The optimizations that actually dominate — shared snapshot context
(10.2), BM25 stats/neighbor caching (10.3), context-based rendering
(10.4) — reduce the evaluation/render share that dominates MCP latency,
without any cache-invalidation risk.

Revisit only if a future profile shows graph load+parse exceeding
~30 % of warm MCP latency on the target workload.
