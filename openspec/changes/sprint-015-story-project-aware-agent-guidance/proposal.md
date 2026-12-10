# Make KG-first conditional, concise and actionable

## Why

The updated OpenCode report corrects the earlier assumption: non-project sessions use host and general graphs productively, including repeated kernel notes. The issue is choosing the appropriate knowledge domain, not excluding non-project work. The workflow should reduce syntax retries, unnecessary reference calls and accidental graph dumps while preserving deliberate cross-session memory.

## What Changes

- Publish a short project-scoped AGENTS.md template and update the shipped skill, MCP instructions and quickstart.
- Prefer typed reads for retrieval, use exact identifiers, stop after an unhelpful search, and verify historical facts against current sources.
- Route project, host and general knowledge to the matching configured graph; skip only tasks without a plausible memory need. Document explicit durable writes after completed work; no automatic indexing.

## Capabilities

### New Capabilities

None. This change extends existing capabilities.

### Modified Capabilities

- `deterministic-core`: Scoped agent guidance.

## Impact

skills/kg/SKILL.md, docs/mcp.md, docs/getting-started.md, README.md, new docs/agents-kg-template.md, src/bin/kg-mcp.rs server instruction string, docs/troubleshooting.md. Depends on sprint 014 and integrates both sprint-015 response-budget stories' docs after merge. No EYG repository edits.

## Delivery

Follow the dependency order and shared completion gate in openspec/README.md. Planning only: no runtime implementation, release tag or publication in this change's creation.
