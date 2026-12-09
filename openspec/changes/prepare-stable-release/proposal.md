## Why

KG still declares version 0.3.0 despite removed interfaces and changed contracts. Release only after data integrity, CI, typed API, performance and realistic retrieval quality are verified. Prepare a release candidate without publishing it automatically.

## What Changes

- Verify release contract, version/MSRV, changelog, migration and installer artifacts, including kg-tui and its documented search workflow.
- Produce an evidence-based go/no-go release record; no tag or publication without separate user authorization.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `release-verification`: strengthen the existing contract for this sprint.

## Impact

See design.md for production and test paths. No scanner, feedback, FUSE, SDK, embedded LLM or unrelated feature work. Depends on: modernize-knowledge-explorer.
