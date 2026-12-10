## Why

The existing release gate has 3 positive queries and retrieval fixtures cover 9 BM25/11 fuzzy positive cases. These demonstrate correctness, not realistic project memory quality. Measure useful context, false positives and context cost on independently fixed, representative tasks.

## What Changes

- Build reproducible synthetic project-memory corpora and task-oriented golden queries.
- Evaluate relevant evidence, ranking, no-match behavior and context size through actual CLI/MCP.
- Add a deterministic offline release quality gate; no runtime LLM judge, feedback learning or scanner.
- Freeze explicit multi-term, phrase, numeric, exclusion, filter and explanation fixtures in addition to the existing ranked retrieval corpus.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `retrieval-quality`: strengthen the existing contract for this sprint.

## Impact

See design.md for production and test paths. No scanner, feedback, FUSE, SDK, embedded LLM or unrelated feature work. Depends on: optimize-retrieval-performance.
