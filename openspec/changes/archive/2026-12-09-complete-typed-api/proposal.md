## Why

Core CRUD/search already uses typed results, but review, KQL, create, merge and imports still flow through text_outcome; storage warnings and uncertainty were not represented across the whole MCP contract. Finish the existing application boundary, not a new architecture.

## What Changes

- Native typed results for graph mutations and machine-readable knowledge queries.
- One commit/error/warning contract for CLI, Rust API and MCP; preserve supported command syntax and existing text compatibility.
- Request-local event log settings; no global per-request mutation state.
- Shared ranked/ANY/ALL/PHRASE/EXACT-ID search, literal technical tokens, filters, stable paging and two-level diagnostics for CLI, MCP and TUI; follow search-contract.md.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `application-contract`: strengthen the existing contract for this sprint.
- `retrieval-quality`: additive explicit match modes and score diagnostics without changing default ranking.

## Impact

See design.md for production and test paths. No scanner, feedback, FUSE, SDK, embedded LLM or unrelated feature work. Depends on: complete-verification-gates.
