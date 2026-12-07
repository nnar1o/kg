## 1. Contract and core execution

- [x] 1.1 Add characterization tests for current supported CLI/MCP/SCL commands and result semantics. Introduce shared command, scope, result and error types with serialization tests; document stable fields.
- [x] 1.2 Move find/get/stats/validation and node/edge/note CRUD through typed app boundary. Keep current CLI wrapper and renderer behavior; ensure a single source of result IDs, scores, errors and commit warnings. Replace string classification for these commands.
- [x] 1.3 Route remaining supported operations through the same dispatcher without removing features; preserve CLI text and JSON contracts. Unit-test enum variants and error mapping. Keep TUI functional.

## 2. MCP script extraction (can start characterization independently; integrate after 1.1)

- [x] 2.1 Extract scope normalization and script orchestration from kg-mcp.rs. Use the same CLI/SCL parser/command types; preserve graph/use/canonical precedence, global operations, comments/quoting and distinct strict meanings.
- [x] 2.2 Implement per-step structured results and typed errors, preserve compatibility fields, isError and no-rollback semantics. Handle non-ASCII diagnostic truncation safely. Test strict stop, best_effort continue, malformed request, explicit graph override, no cross-request state and prior committed result preservation.
- [x] 2.3 Verify tools/list exactly three tools and help/schema match active interface. Delete superseded duplicated parsing and text scraping; no alternate MCP-only business logic.

## 3. Integration and docs

- [x] 3.1 Run cargo test --test mcp_integration, --test scl, --test cli_smoke, --test graph_query, --test graph_mutation. Add parity tests for semantic results and errors through CLI and actual stdio MCP.
- [x] 3.2 Document request/result JSON examples, modes, error codes, scope and compatibility in docs/mcp.md and docs/scl.md. Add Unreleased note, common sprint gate, OpenSpec validation.
