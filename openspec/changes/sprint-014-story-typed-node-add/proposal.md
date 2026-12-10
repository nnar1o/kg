# Restore typed node creation for durable memory

## Why

The updated external report records 0/6 successful calls to historical kg_node_add and 9/12 saved notes reused in later sessions. Current master has no kg_node_add. The historical -32011 error cannot be attributed to current code without the original version/client. Introduce a new typed create-only adapter using the current application, eliminating script quoting/parser failures.

## What Changes

- Add failing real stdio tests for required/invalid fields, literal values, graph routing, source/fact/alias round trip and error hints.
- Extract/reuse typed application dispatch and implement typed creation adapter with shared scope, validation, locking and commit path; register kg_node_add.
- Compare persisted data against canonical CLI create with fixed dates; assert duplicate conflict, no wrong-target writes and graph fingerprints.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `application-contract`: see the normative delta.

## Impact

New src/mcp/write.rs, src/mcp/mod.rs, src/bin/kg-mcp.rs, shared typed dispatch seam in src/lib.rs, src/app/graph_node_edge.rs only if required, tests/mcp_node_add.rs, docs/changelog. Develop DTOs and mutation tests in parallel; integrate after default-graph and graph-discovery. Typed-read owner coordinates final six-tool enumeration. No separate writer, upsert or graph-format change.
