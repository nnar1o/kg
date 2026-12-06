## Acceptance harness

Reuse tests/mcp_integration.rs process client and tests/common where practical; create tests/agent_workflows.rs and fixtures under tests/fixtures/agent-workflows/. Start real kg-mcp child with isolated cwd, HOME/config and temp graphs, JSON-RPC initialize/tools/list/tools/call, explicit request timeouts and child cleanup. No external service, live LLM, real home files or network. A deterministic scripted client stands in for an agent; it must consume tool schema/typed responses and execute realistic operations, not call internal functions instead.

Scenarios:
1. Bootstrap/list/create graph, inspect kg_schema/kg_help, explicit graph scope, add nodes/relations/facts/notes, find/get/KQL, validate and reopen; compare expected semantic graph.
2. Two graphs: use directive, explicit override, no cross-call leakage, errors never touch wrong graph.
3. Mixed success/failure script in strict and best_effort modes, compare partial commits and structured error/warnings.
4. Legacy .kg/JSON/redb fixture with retired metadata and generated records: read, explicit edit, export/reload, no lost knowledge/no retired features; fail closed on invalid schema, recover cache and process lock.
5. Quality review -> explicit edit -> review, no auto-update. Validate deterministic golden metrics.
6. Run CLI install/quickstart contract against built binaries, confirm tool names/help/examples. Verify binary release artifacts for supported OS targets; no live publication from tests.

Use semantic fixture assertions, fixed dates/seeds and temporary paths. Platform-specific tests should clearly report unsupported durability primitives, not silently skip required invariants. Test graph primary commits, not only return text. Preserve existing tests and benchmarks.

## CI and release

Update ci.yml to run cargo test, cargo fmt --all -- --check, cargo clippy --all-targets -- -D warnings, cargo bench --no-run. Test matrix Ubuntu/macOS/Windows for supported targets; avoid duplicating same jobs unnecessarily. Dedicated deterministic fixture quality gate must enforce documented minimum case coverage and exact expected scenarios/thresholds from sprint 4 (no empty golden-set success); do not introduce wall-time flaky test assertions. Retain benchmark artifact with graph sizes, seed, host and commit; document review of >20% median regression on same host. Check OpenSpec validation in planning/implementation workflow where CLI available; document exact install/version if adding CI tool. Ensure tests fail on missing fixture or unexpected MCP protocol result.

Audit .github/workflows/release.yml, install.sh and RELEASE.md against actual supported binaries/platforms. Keep real publishing separate from CI; no release version bump or tag as part of tests. Document release prerequisites, migration/backup and recovery procedures, artifact verification/checksums when produced and known constraints. No claims that unavailable historical logs were verified.
