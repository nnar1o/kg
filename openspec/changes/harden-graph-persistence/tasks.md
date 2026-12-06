## 1. Locking (parallel leaf story with validation tests)

- [ ] 1.1 Add subprocess tests for lock contention, timeout, kill/reacquire and different-path same basename. Replace graph_lock.rs with OS-held locks and monotonic timeout. Use canonical identity and persistent file; preserve KG_GRAPH_LOCK_TIMEOUT_MS.
- [ ] 1.2 Audit and route all write paths through lock-before-load; include create, merge, imports, lazy migration and legacy auto-save. Add two-writer test proving both committed changes survive. Add graph-read test showing no rewrite for current-format graphs and migration collision test.

## 2. Candidate validation (schema/ops tests)

- [ ] 2.1 Add malformed/unreadable schema tests with unchanged file/database. Propagate GraphSchema::discover error, apply built-in checks when no custom schema. Include meaningful schema path in error.
- [ ] 2.2 Validate final candidate for add/modify/remove, relation edits, imports and merge before persistence. Verify custom uniqueness, relation constraints and invalid references; existing legacy data remains readable. Test each bypass and dry-run with snapshots.

## 3. Commit boundary and cache safety (after lock interface agreed)

- [ ] 3.1 Refactor graph.rs atomic_write/save and redb save in storage.rs to separate required primary commit from derived artifacts. Add deterministic fault seams. Implement sync/replace/cleanup and explicit committed/not-committed/uncertain diagnostic; do not claim rollback after commit.
- [ ] 3.2 Add source fingerprint/version to BM25 and offset sidecars; atomically publish, validate before use, fallback on missing/stale/corrupt cache. Add failure-after-commit tests verifying successful committed result with warning and updated find/get; no duplicate mutation.
- [ ] 3.3 Verify backup/migration/history and event-log warning behavior for pre/post-commit faults on both backends. Preserve original graph on failed required migration backup.

## 4. Integration gate

- [ ] 4.1 Run cargo test --test graph_mutation, --test graph_create, --test graph_query, --test mcp_integration and new process/fault tests; run common sprint gate. Review every store.save_graph caller and all error paths. Document locking, backup, cache recovery and schema errors in troubleshooting; add Unreleased note and OpenSpec validation.
