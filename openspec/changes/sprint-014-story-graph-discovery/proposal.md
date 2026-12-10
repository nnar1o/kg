# Unify graph discovery and graph-required recovery

## Why

The updated external OpenCode report records 12 graph_required failures, including five in project sessions, and bogus .git/README entries from list graphs. Current src/mcp/script.rs discover_graph_names enumerates every file stem in the graph root. The MCP resource handler and GraphStore::list_graphs differ. Agents using project, host and general graphs need valid selectable names and one-call recovery, not guesses.

## What Changes

- Add failing storage and stdio regression tests for invalid entries, backend formats, configured aliases/directories and duplicate names; prove advertised names resolve to displayed graph.
- Unify backend inventory and readonly resolution; replace SCL and resource discovery copies; preserve global list and explicit paths without migration.
- Add bounded graph_required hints in script and typed tools, test empty/unavailable inventory, valid names, no scope fallback and UTF-8 budget.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `application-contract`: see the normative delta.

## Impact

src/storage.rs, src/lib.rs, src/config.rs if necessary, src/mcp/script.rs, src/mcp/scope.rs, src/bin/kg-mcp.rs, tests/mcp_graph_discovery.rs, docs and changelog. Develop inventory/tests in parallel with default-graph; integrate shared scope/error code after its merge. No automatic selection, migration or repo scanning.
