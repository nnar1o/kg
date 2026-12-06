## Why

Current find performs retrieval separately for access logging and output rendering. BM25 index lookup repeatedly resolves nodes and extracts terms. The golden-set nDCG denominator uses the number of returned results rather than the requested k. This makes search slower and can overstate quality.

## What Changes

- One evaluated result per query, reused by CLI/MCP/render/logging.
- Deterministic ordering and efficient indexed lookup without changing intended relevance.
- Correct and reproducible retrieval metrics, representative golden fixtures and benchmark evidence.
- Reduce unnecessary full index rebuilds where measurements justify it, retaining sprint 2 safety.

## Capabilities

### New Capabilities
- `retrieval-quality`: reproducible lexical retrieval and measurable quality/performance.

### Modified Capabilities
- None.

## Impact

src/output.rs, src/index.rs, src/text_norm.rs, src/app/graph_node_edge.rs, src/lib.rs baseline logic, src/find_render.rs, src/storage.rs, tests/baseline.rs, tests/graph_query.rs, benches. Preserve imported vector search as separate mode; no embedding provider or feedback.

Depends on: unify-application-api.
