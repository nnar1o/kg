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
