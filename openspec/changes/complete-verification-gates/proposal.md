## Why

The latest audit found stale roadmap and migration documents, a release gate using three easy positive queries, and acceptance coverage of old quality commands instead of quality review. Windows CI compilation is repaired in sprint 7; this change makes verification and documentation trustworthy.

## What Changes

- Require real matrix, failure propagation, meaningful acceptance and explicit evidence before completion.
- Exercise actual quality review via CLI/MCP and verify persisted state and snapshot safety.
- Reconcile documentation and CI/runbook with the current supported interfaces and release targets.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `release-verification`: strengthen the existing contract for this sprint.
- `deterministic-core`: strengthen the existing contract for this sprint.

## Impact

See design.md for production and test paths. No scanner, feedback, FUSE, SDK, embedded LLM or unrelated feature work. Depends on: fix-data-integrity.
