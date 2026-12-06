## 1. Offline agent acceptance (parallel scenario groups)

- [ ] 1.1 Extract reusable MCP child harness from tests/mcp_integration.rs/tests/common, with timeout, isolated cwd/HOME, deterministic temp fixtures and guaranteed cleanup. Add tests/agent_workflows.rs and fixture README.
- [ ] 1.2 Implement scenario groups 1–3 (bootstrap CRUD/query, graph isolation, strict/best_effort) using actual stdio tools and typed responses; assert persisted state through CLI/reload.
- [ ] 1.3 Implement scenario groups 4–5 (legacy migration, schema/cache/lock recovery and review workflow). Reuse earlier fault seams and fixtures; test unchanged graph on failed operations and explicit edit behavior.
- [ ] 1.4 Implement scenario 6: supported CLI/MCP quickstart contract from built binaries, documented examples, help consistency, no removed commands. Keep all tests offline.

## 2. CI and quality gates (independent of harness until integration)

- [ ] 2.1 Update ci.yml to Linux/macOS/Windows test matrix, strict Clippy, formatting and bench compilation. Avoid redundant benchmark execution per platform; upload representative benchmark results with metadata.
- [ ] 2.2 Add deterministic golden fixture gate from sprint 4 (coverage, expected metrics and no empty evaluation). Fail if fixture missing or unexpected protocol/graph state. Integrate agent_workflows into normal cargo test.
- [ ] 2.3 Audit release.yml, install.sh and RELEASE.md for actual target/artifact coverage, checksums and documentation; test local package/build behavior without publishing. Write release/runbook and rollback checks.

## 3. Final gate

- [ ] 3.1 Run cargo test --test agent_workflows, all existing tests, strict Clippy, format, benchmark compile and representative bench; validate OpenSpecs. Verify CI for each available platform and record exact statuses; do not mark unsupported/unrun checks as passed.
- [ ] 3.2 Review final docs, active specs and removed feature regression checks; record commit, tests, quality metrics, benchmark evidence, known limitations and remaining decisions. No auto release/tag.
