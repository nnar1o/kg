## Scope

src tests and CI only as needed for verification; use tests/agent_workflows.rs, tests/common/mcp.rs, tests/release_gate.rs, tests/retrieval_quality.rs, tests/review_engine.rs, .github/workflows/ci.yml, docs/release-verification.md, docs/troubleshooting.md, README, skills/kg/SKILL.md, CHANGELOG, Cargo.toml, clippy.toml and openspec/README.md. No new product feature.

## Required gates

CI: test on ubuntu-latest, macos-latest, windows-latest, fail-fast false; strict lint, fmt and bench compile; benchmark step explicit shell bash and set -euo pipefail or run cargo bench to file and preserve exit code. Add an executable gate test with a mock failed command followed by tee to demonstrate nonzero propagation. Pin/declare rust-version = "1.89" if actual dependency/toolchain verifies it; if minimum higher, determine supported minimum by compiling locked dependencies and document exact value (do not lower dependency versions blindly). Test minimum Rust separately on Linux with cargo check --locked --all-targets. All normal jobs run cargo --locked equivalent. Record commit SHA and job status, test count, skipped specialized platform scenarios and reason. Existing ignored hold_lock_helper is a child-process entry point invoked by a test, not omitted coverage; document it explicitly. No blanket ignores, continue-on-error, deletion of assertions or replacement of acceptance with mock application code.

## Acceptance

Replace workflow_review_is_read_only_and_followed_by_explicit_edit's use of missing-descriptions/facts with real quality review --as-of 2026-01-02T00:00:00Z --limit 50 --json; assert code, evidence, question and total, make one explicit edit, re-review same as_of and verify only target finding disappears. Until sprint 9 review is Text: parse its JSON only in the test as temporary compatibility, not production; sprint 9 switches to native typed data. Add tests for expired and invalid dates, limit, graph bytes before/after, strict vs best effort, exact three tools and scope isolation. Reuse sprint 7 fixtures and compare all supported fields (not existence only). Test IPC timeouts, child cleanup and isolated HOME/USERPROFILE. Add negative test of benchmark/quality gate on failed input. Ensure existing 9-positive BM25/11-positive fuzzy retrieval fixtures and no-match cases run in normal cargo test. Sprint 11 expands corpus.

## Documentation

Roadmap lists only active changes and links historical archive for 1–6; status archived is not release-ready. Update docs/release-verification.md stale statement that quality review is absent; migration/read behavior follows sprint 7, not old changelog. Reconcile CHANGELOG Unreleased vs historical 0.3.0 with actual release tag/history; preserve historical feedback statement only in historical section, do not invent release dates. README/skill/MCP/SCL/help and examples accurately reflect supported scope and flags. Fix links; verify documented quickstart through actual binaries in temp directory. Document Rust MSRV, CI matrix and supported artifacts (Linux x86_64, macOS Intel/ARM; Windows test-only unless explicitly changed). No version bump before the prepare-stable-release change (sprint 13); publication always requires separate authorization.

## Ownership

CI/MSRV, acceptance tests and documentation are independent leaf stories; integrate common fixtures once. Gate must be green on exact final commit, not a preceding commit.
