# Bound agent-facing MCP responses without losing evidence

## Why

The production report observed responses up to 12,832 characters. Legacy output-size is a target, not a strict cap; the legacy script result duplicates rendered stdout in content and structuredContent. The agent-facing reads need predictable total cost, correct omission semantics and compact evidence.

## What Changes

- Implement hard UTF-8 serialized response budgets for typed read tools.
- Return compact evidence, accurate counts, safe truncation and explicit expansion; remove redundant stdout on the new read path.
- Measure complete MCP result bytes, including text/structured duplication, against existing context fixtures. Preserve explicit legacy script response mode; default compact script presentation is defined by the sibling story.

## Capabilities

### New Capabilities

None. This change extends existing capabilities.

### Modified Capabilities

- `application-contract`: Bounded agent read responses.
- `retrieval-quality`: Agent-facing context budget.

## Impact

src/mcp/read.rs, new src/mcp/read_budget.rs, src/bin/kg-mcp.rs, tests/mcp_read_tools.rs or tests/mcp_read_budget.rs, tests/context_size.rs, tests/fixtures/project-memory/measure_context.py and docs/mcp.md. Depends on completed sprint 014. Explicit kg response_mode:legacy remains the compatibility and unrestricted detail path.

## Delivery

Follow the dependency order and shared completion gate in openspec/README.md. Planning only: no runtime implementation, release tag or publication in this change's creation.
