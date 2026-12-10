# Bound default script, help and schema responses

## Why

The updated report attributes 309k characters (47% of all returned characters) to one session dumping subgraphs, and about 16% to repeated help/schema. Bounding only new typed reads leaves the universal kg tool unbounded by default. Current ScriptOutcome echoes command, stdout and native data; schema/help expose detailed payloads routinely.

## What Changes

- Freeze fixed large read/subgraph/list/KQL, help/schema, Unicode and mixed-script fixtures; add failing default compact and exact explicit legacy tests, capture baseline serialized sizes.
- Implement compact DTOs/projection with shared serializer, response_mode/budget and preflight; preserve normalized execution and strict/best_effort.
- Protect mandatory mutation/export receipts, warning codes/errors/IDs; test explicit overflow exception, uncertainty/no retry and optional read omission.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `application-contract`: see the normative delta.
- `retrieval-quality`: see the normative delta.

## Impact

src/bin/kg-mcp.rs, src/mcp/script.rs, src/mcp/help.rs, new src/mcp/compact.rs or shared response-budget module, tests/mcp_script_budget.rs, tests/context_size.rs, docs/changelog. Depends on sprint 014; coordinate serializer and byte unit with bounded-read-responses, docs with guidance. Intentional default presentation change; explicit legacy mode preserves previous CLI/MCP grammar and execution.
