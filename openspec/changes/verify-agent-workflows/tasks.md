## 1. Offline agent acceptance (parallel scenario groups)

- [x] 1.1 Extract reusable MCP child harness from tests/mcp_integration.rs/tests/common, with timeout, isolated cwd/HOME, deterministic temp fixtures and guaranteed cleanup. Add tests/agent_workflows.rs and fixture README.
- [x] 1.2 Implement scenario groups 1–3 (bootstrap CRUD/query, graph isolation, strict/best_effort) using actual stdio tools and typed responses; assert persisted state through CLI/reload.
- [x] 1.3 Implement scenario groups 4–5 (legacy migration, schema/cache/lock recovery and review workflow). Reuse earlier fault seams and fixtures; test unchanged graph on failed operations and explicit edit behavior.
- [x] 1.4 Implement scenario 6: supported CLI/MCP quickstart contract from built binaries, documented examples, help consistency, no removed commands. Keep all tests offline.

## 2. CI and quality gates (independent of harness until integration)

- [x] 2.1 Update ci.yml to Linux/macOS/Windows test matrix, strict Clippy, formatting and bench compilation. Avoid redundant benchmark execution per platform; upload representative benchmark results with metadata.
- [x] 2.2 Add deterministic golden fixture gate from sprint 4 (coverage, expected metrics and no empty evaluation). Fail if fixture missing or unexpected protocol/graph state. Integrate agent_workflows into normal cargo test.
- [x] 2.3 Audit release.yml, install.sh and RELEASE.md for actual target/artifact coverage, checksums and documentation; test local package/build behavior without publishing. Write release/runbook and rollback checks.

## 3. Final gate

- [x] 3.1 Run cargo test --test agent_workflows, all existing tests, strict Clippy, format, benchmark compile and representative bench; validate OpenSpecs. Verify CI for each available platform and record exact statuses; do not mark unsupported/unrun checks as passed.
- [x] 3.2 Review final docs, active specs and removed feature regression checks; record commit, tests, quality metrics, benchmark evidence, known limitations and remaining decisions. No auto release/tag.

## Verification record (2026-12-07)

- Implementation commit: `42b8c04`.

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --all-targets -- -D warnings`: pass.
- `cargo test --all-targets`: pass, 384 tests; `agent_workflows` 10, `release_gate` 3, `mcp_integration` 15.
- `cargo bench --no-run`: pass. Representative `large_graph --quick` (20,000 nodes): serialize 51.3 ms, parse 62.8 ms, worst-case get 17.8 us, fuzzy find 1.089 s, BM25 without index 4.319 s, BM25 with index 4.523 s.
- `cargo build --release --bins`: pass (`kg`, `kg-mcp`, `kg-tui`).
- `cargo package --allow-dirty`: packaged and verified 168 files; only pre-existing yanked `pin-project-lite` warning.
- `openspec validate verify-agent-workflows --strict` (OpenSpec 2.2.0): pass.
- Local platform: macOS (darwin arm64) verified. Linux and Windows jobs are configured in CI but were not executed from this session, so they remain unverified locally and are not claimed as passed.
- Quality gate: 3/3 cases, 3/3 top-1 hits, hit_rate/top1/MRR/nDCG = 1.0; fixture graph 4 nodes, 2 missing descriptions and 2 missing facts.
- Known limitation: this branch does not contain the preceding `add-knowledge-review` command; scenario 5 uses the existing deterministic `quality missing-descriptions`/`missing-facts` review, which is read-only and followed by explicit edits.
- No release or tag was created.
