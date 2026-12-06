## Why

The existing CI runs tests, formatting, Clippy and benchmarks on Ubuntu. It does not prove complete agent workflows, cross-platform persistence, deterministic retrieval quality or installation artifacts. A release must have reproducible evidence, not historical done labels.

## What Changes

- End-to-end acceptance fixtures exercising real CLI and stdio MCP without live AI dependency.
- Cross-platform CI, strict lint, deterministic quality gates, benchmark evidence and documented release/rollback steps.
- Validate installed binary/help/documentation paths and compatibility with legacy stored data.

## Capabilities

### New Capabilities
- `release-verification`: repeatable offline verification and release criteria.

### Modified Capabilities
- None.

## Impact

tests/, tests/common, .github/workflows/ci.yml, release.yml, docs/troubleshooting.md, RELEASE.md, README and acceptance fixtures. No new runtime service, AI provider, SDK or FUSE.

Depends on: add-knowledge-review.
