# Add low-friction typed MCP search and get

## Why

The script runner exposes SCL and canonical grammar through a long tool description. Agents must build commands even for the common read path. Typed read tools remove quoting/grammar retries and make the common operation discoverable.

## What Changes

- Add kg_find and kg_get alongside the existing three tools.
- Expose typed arguments and native results; use shared search/get execution, not SCL string interpolation or a second ranker.
- Keep legacy kg, kg_help and kg_schema fully supported; make the expanded tool set intentional.
- Accept unquoted multiword short SCL find/search queries without breaking canonical independent multi-query syntax; provide concise repair for invalid flags.

## Capabilities

### New Capabilities

None. This change extends existing capabilities.

### Modified Capabilities

- `application-contract`: Typed MCP read tools.
- `deterministic-core`: Deterministic feedback-free retrieval.

## Impact

src/bin/kg-mcp.rs, src/mcp/mod.rs and new src/mcp/read.rs, src/search/session.rs only if a shared read seam is needed, src/app/contract.rs, tests/mcp_read_tools.rs, existing tool-list contract assertions, docs. Depends on sprint-014-story-default-graph for final integration; implementation of read DTOs/tests may proceed in parallel. No legacy response shape change.

## Delivery

Follow the dependency order and shared completion gate in openspec/README.md. Planning only: no runtime implementation, release tag or publication in this change's creation.
