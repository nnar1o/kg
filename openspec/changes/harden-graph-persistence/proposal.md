## Why

The current file lock can survive process death. Custom schema discovery errors are suppressed in the CLI execution path. redb commits the graph before writing its BM25 sidecar, so index failure can be reported as a failed mutation after the graph has actually changed. Legacy reads can also rewrite a graph.

## What Changes

- Process-death-safe per-graph locking, explicit commit boundary and durable atomic file writes.
- Fail closed on malformed custom schemas; enforce built-in and custom constraints across write paths.
- Version/fingerprint derived indexes and recover from stale/missing/corrupt caches without corrupting graph or misreporting committed mutations.
- Test crashes, concurrent writers, migration and sidecar failure.

## Capabilities

### New Capabilities
- `safe-persistence`: validated, recoverable and consistently reported graph persistence.

### Modified Capabilities
- None.

## Impact

src/graph_lock.rs, graph.rs, storage.rs, cache_paths.rs, lib.rs, schema.rs, graph_merge.rs, app mutation/import handlers, event_log.rs and tests. Existing .kg/JSON/redb formats and legacy read support remain; do not change backend choice or add a new database.

Depends on: simplify-core-scope.
