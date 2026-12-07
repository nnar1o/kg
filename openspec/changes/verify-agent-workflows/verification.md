# Verification record: verify-agent-workflows

- Date: 2026-12-07
- Branch: `change/verify-agent-workflows`
- Base commit: `6d9af23`
- Implementation commit: `42b8c04`
- Follow-up verification commits: `ae53762`, `57e326a`
- OpenSpec CLI: 2.2.0

## Results

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --all-targets -- -D warnings` | pass |
| `cargo test --all-targets` | pass, 384 tests |
| `cargo test --test agent_workflows` | pass, 10 scenarios |
| `cargo test --test release_gate` | pass, 3 gates |
| `cargo test --test mcp_integration` | pass, 15 tests |
| `cargo bench --no-run` | pass |
| `cargo bench --bench large_graph -- --quick` | pass |
| `cargo build --release --bins` | pass |
| `cargo package --allow-dirty` | pass (168 files; pre-existing yanked `pin-project-lite` warning) |
| `openspec validate verify-agent-workflows --strict` | pass |

Representative benchmark, 20,000 nodes, quick mode on macOS arm64:

| Workload | Time |
| --- | --- |
| serialize pretty | 51.291 ms |
| parse JSON | 62.811 ms |
| worst-case get | 17.799 us |
| fuzzy find | 1.0892 s |
| BM25 find without index | 4.3190 s |
| BM25 find with index | 4.5225 s |

Quality gate: 3/3 golden cases, 3/3 top-1 hits, hit rate/top-1/MRR/nDCG all
1.0; fixture graph 4 nodes, 2 missing descriptions, 2 missing facts. The gate
rejects a missing fixture, an empty fixture and three all-negative cases.

## Platform evidence

| Platform | Status |
| --- | --- |
| macOS arm64 (local) | verified |
| Ubuntu (CI matrix) | configured, not executed from this session |
| Windows (CI matrix) | configured, not executed from this session |

Linux and Windows are not claimed as passed. Platform statuses must be read
from the actual CI run URL before a release is declared ready.

## Known limitations and decisions

- The preceding `add-knowledge-review` sprint is not present in this branch.
  Scenario 5 therefore exercises the existing deterministic
  `quality missing-descriptions` and `quality missing-facts` reports as the
  read-only review, followed by an explicit edit and re-review.
- Golden expectations use the current baseline metric implementation. The
  later retrieval sprint may intentionally change nDCG; a changed expectation
  needs a documented rationale.
- No release or tag was created. Release publishing remains tag-only and
  outside CI tests.
- No historical platform logs are claimed as verified.

## Integration with master

This branch was based on `6d9af23`. Before merge, `master` (at `ecf6de1`)
advanced with the archived `harden-graph-persistence`,
`improve-deterministic-retrieval` and `add-knowledge-review` changes. The merge
adopted master's newer contracts where they superseded this branch:

- **Writer lock.** Master replaced the hand-rolled create-new lock file with an
  OS-held advisory lock that the kernel releases on process death, so a stale
  lock can no longer exist. `KG_GRAPH_LOCK_STALE_MS` and `remove_stale_lock`
  were dropped with their unit test, and `src/graph_lock.rs` is master's
  version unchanged.
- **Lock scenario.** `workflow_recovers_stale_cache_and_crashed_writer_lock`
  became `workflow_recovers_stale_cache_and_leftover_lock_file`. It still
  rebuilds a stale cache, then proves the new guarantee: a lock file left by a
  killed writer is inert, the next write succeeds and persists, and the lock
  file is deliberately kept on disk for reuse. A killed-process assertion is
  not added because the harness has no deterministic way to hold the lock from
  a second process; master's `graph_lock` unit tests cover concurrent writers.
- **MCP tests.** The branch's extraction into `tests/common/mcp.rs` was kept
  together with master's review-parity test; `run_kg_cli` moved into the shared
  harness and `add_review_node` stays local to `tests/mcp_integration.rs`.
- **Legacy fixture.** The fixture nodes now carry ids the write-time validator
  accepts (`^:graph_info` with type `^`, `verylegacy:generated_record`), which
  is also what older `kg` versions wrote for graph info. Retired feedback
  metadata, scan flags, the graph-info node and the generated record are still
  covered by read, explicit edit, export and reload. Migrated legacy ids that
  do not satisfy the current schema (for example `x:legacy` of type
  `verylegacy`) stay readable but a later mutation fails closed, as
  `safe-persistence` requires; master's migration tests cover that read path.
- **Benchmark ids.** `benches/cli_e2e.rs` generated `type:<n>` node ids, which
  the new write-time validation rejects and which made `cargo test
  --all-targets` fail on master too. Ids are now `type:node<n>`, matching the
  other helper in the same file.
