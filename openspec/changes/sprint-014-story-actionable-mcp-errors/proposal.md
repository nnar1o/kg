# Make MCP failures actionable and prevent parser fallthrough

## Why

The complete external OpenCode report records 73 errors (29 NOT_FOUND, 26 PARSE, 12 GRAPH_REQUIRED, four MISSING_FIELD, two other) and 45 same-tool retries after failures. Historical tools kg_command and kg_node_add returned protocol parsing failures; current master advertises neither. Canonical kg <graph> node find is still supported, so a historical command targeting a missing graph is not proof of obsolete grammar. The current script runner falls through on SCL UNKNOWN_VERB even when a recognized verb has invalid arguments, allowing misleading CLI/graph errors. Fix current failure boundaries and provide a single corrective action instead of adding redundant tools or guessing graph names.

## What Changes

- Add failing SCL/MCP tests reproducing recognized invalid syntax fallthrough, missing fields, invalid flag/quotes, absent graph/node, reported unsupported forms and valid canonical fallback; assert zero unintended mutations.
- Separate recognized SCL errors from canonical fallback, validate command syntax before execution and add typed reason/recovery at originating boundary; integrate graph hints and typed read/write errors without changing stable codes or commit semantics.
- Test real stdio invalid params vs semantic errors, no-match success, canonical compatibility, one-step recovery, strict/best_effort and no uncertain-write retry; document kg_command migration without reintroducing it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `application-contract`: see the normative delta.

## Impact

src/scl.rs, src/mcp/script.rs, src/mcp/scope.rs, src/app/contract.rs and typed MCP adapters from sibling stories, src/bin/kg-mcp.rs, tests/mcp_error_recovery.rs, existing SCL/MCP tests and docs. Coordinate SCL parser ownership with typed-read owner; error DTO integration after graph-discovery and node-add wiring. No stateful retry tracking, resurrected kg_command, arbitrary legacy aliases or graph migration.
