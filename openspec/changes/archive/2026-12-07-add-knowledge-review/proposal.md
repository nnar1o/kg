## Why

The graph already provides quality reports (missing descriptions/facts, duplicates, edge gaps, checks/audits, similarity clusters), but an agent lacks a compact, actionable review of stale, incomplete and inconsistent knowledge. KG should provide evidence, not autonomously decide what is true.

## What Changes

- Deterministic read-only knowledge review using existing quality/validation signals.
- Stable machine-readable findings, evidence and suggested questions; deterministic prioritization and bounded output.
- Explicit temporal validity and structural inconsistencies, not speculative semantic contradiction detection.
- Agents apply reviewed changes through ordinary explicit graph commands.

## Capabilities

### New Capabilities
- `knowledge-review`: actionable, bounded quality review without autonomous learning or LLM calls.

### Modified Capabilities
- None.

## Impact

src/analysis.rs, src/validate.rs, src/schema.rs, src/cli.rs, src/app/graph_query_quality.rs, typed API and docs. Reuse existing quality functionality; no scanner, feedback, autonomous consolidation, source network access or automatic changes.

Depends on: improve-deterministic-retrieval.
