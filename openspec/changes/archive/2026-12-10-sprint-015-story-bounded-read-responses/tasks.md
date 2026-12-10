# Tasks: Bound agent-facing MCP responses without losing evidence

## 1. Implementation and verification (TDD)

- [x] 1.1 Add failing boundary tests for both tools: default and explicit cap, min/max/invalid budgets, Unicode and JSON escapes, huge descriptions/facts/sources/IDs/errors, no matches, too-small identity error, full output, monotone next_offset, accurate omitted counts and preservation of IDs/scores, same snapshot and one evaluation.
- [x] 1.2 Implement budget DTO serialization and deterministic packing in src/mcp/read_budget.rs with typed output builder; use actual CallToolResult serialization for budget checks, include both content and structuredContent and isError. Verify stable minimal error fits minimum budget.
- [x] 1.3 Wire budget_bytes and detail into both tools; test no stdout duplicate, text/native semantic parity, no recursively expanded neighborhood, no unbounded debug field and explicit legacy script compatibility; coordinate new compact defaults with the sibling story.
- [x] 1.4 Extend context_size tests and existing measurement script, capture before/after same queries/fixture commit and separate bytes/wire/tokens. Enforce 1200/3000 defaults, explicit bounds and conditional evidence coverage target without changing the frozen oracle.
- [x] 1.5 Document field omission/truncation/next_offset and full detail/explicit response_mode:legacy unbounded path; update changelog. Run focused tests plus full roadmap gate; record measured p50/p95/max and coverage; archive only after verified gate.
