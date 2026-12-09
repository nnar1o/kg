## Why

The 20k-node Criterion run 47913867217 showed median BM25 indexed 1.291 s, uncached 2.108 s, fuzzy 0.924 s and adaptive rendering 0.525 s. These are operation benchmarks, not MCP latency. Improve hot paths with evidence while preserving deterministic ranking and snapshot consistency.

## What Changes

- Profile first, remove repeated whole-graph work and redundant allocations in retrieval/rendering.
- Reuse query context and verified indexes across queries on the same snapshot, including a long-lived read-only search session for TUI.
- Measure real CLI and stdio MCP warm/cold latency; do not weaken relevance, correctness or durability.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `retrieval-quality`: strengthen the existing contract for this sprint.

## Impact

See design.md for production and test paths. No scanner, feedback, FUSE, SDK, embedded LLM or unrelated feature work. Depends on: complete-typed-api.
