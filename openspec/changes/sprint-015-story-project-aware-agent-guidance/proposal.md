# Make KG-first conditional, concise and actionable

## Why

Reported system/configuration sessions often consulted an unrelated project graph; some project sessions used KG late. This is a workflow instruction issue, not a requirement for KG to classify user intent. Existing skill encourages explicit scope and schema/help discovery even for basic reads.

## What Changes

- Publish a short project-scoped AGENTS.md template and update the shipped skill, MCP instructions and quickstart.
- Prefer typed reads for retrieval, use exact identifiers, stop after an unhelpful search, and verify historical facts against current sources.
- Do not require KG for unrelated tasks or automatically index/update graphs.

## Capabilities

### New Capabilities

None. This change extends existing capabilities.

### Modified Capabilities

- `deterministic-core`: Scoped agent guidance.

## Impact

skills/kg/SKILL.md, docs/mcp.md, docs/getting-started.md, README.md, new docs/agents-kg-template.md, src/bin/kg-mcp.rs server instruction string, docs/troubleshooting.md. Depends on sprint 014 and integrates sprint-015-story-bounded-read-responses docs after merge. No EYG repository edits.

## Delivery

Follow the dependency order and shared completion gate in openspec/README.md. Planning only: no runtime implementation, release tag or publication in this change's creation.
