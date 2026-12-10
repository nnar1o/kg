# Resolve a configured MCP default graph

## Why

Production session summaries report repeated graph_required failures, with extra graph discovery and retries. The current server deliberately has request-local scope but does not use the already existing KG_DEFAULT_GRAPH/.kg.toml default_graph settings.

## What Changes

- Resolve an immutable instance default at startup using the existing config discovery, with an explicit --graph NAME override.
- Preserve explicit command, use directive and request precedence; do not persist a last-used graph.
- Keep global operations independent of the configured default; expose actionable errors and document configuration.

## Capabilities

### New Capabilities

None. This change extends existing capabilities.

### Modified Capabilities

- `application-contract`: Explicit graph scope.

## Impact

src/config.rs, src/bin/kg-mcp.rs, src/mcp/script.rs, src/mcp/scope.rs, tests/common/mcp.rs, tests/mcp_integration.rs, docs/mcp.md and skills/kg/SKILL.md. CLI default resolution remains backward compatible; no graph format migration.

## Delivery

Follow the dependency order and shared completion gate in openspec/README.md. Planning only: no runtime implementation, release tag or publication in this change's creation.
