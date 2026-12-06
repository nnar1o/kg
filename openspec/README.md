# KG implementation roadmap — active OpenSpec changes

Planning baseline: master at 72a33e5 (2026-12-06).
These changes are proposed, not implemented. This is the first OpenSpec roadmap for this repository. Historical markdown plans are evidence, not active implementation instructions.

## Product scope

KG is a deterministic local knowledge graph. Keep explicit CRUD, facts, notes, relations, schema validation, KQL, SCL, deterministic lexical retrieval, manual imports/exports, temporal history, the three-tool MCP interface, Rust API, existing storage backends, TUI and imported vectors. AI clients decide what knowledge to acquire and how to interpret it. No repository crawler, automatic symbol/document indexing, feedback learning, FUSE or Python/TypeScript SDK. No autonomous LLM or network embedding provider is proposed.

## Sequential sprints

| Sprint | Change | Priority | Dependency | Exit |
| --- | --- | --- | --- | --- |
| 1 | [simplify-core-scope](changes/simplify-core-scope/proposal.md) | P0 | none | unwanted features removed, legacy data safe, accurate docs |
| 2 | [harden-graph-persistence](changes/harden-graph-persistence/proposal.md) | P0 | 1 | crash-safe locking, fail-closed validation, consistent derived data |
| 3 | [unify-application-api](changes/unify-application-api/proposal.md) | P1 | 2 | typed execution shared by CLI and MCP, predictable results/errors |
| 4 | [improve-deterministic-retrieval](changes/improve-deterministic-retrieval/proposal.md) | P1 | 3 | single-pass retrieval, valid quality metrics, reproducible benchmarks |
| 5 | [add-knowledge-review](changes/add-knowledge-review/proposal.md) | P1 | 4 | read-only deterministic quality review and actionable questions |
| 6 | [verify-agent-workflows](changes/verify-agent-workflows/proposal.md) | P1 | 5 | end-to-end agent contract tests and release gates |

Each change is one sprint. Stories within a sprint may be delegated in parallel only where the listed ownership is disjoint; the integration owner resolves shared files after prerequisites. Changes remain sequential. Do not mark historical plans complete or implement optional features to satisfy them.

## Workflow and release discipline

1. Read the selected change's proposal, design, spec delta and tasks; inspect the current affected production code and tests.
2. Run the existing test suite before edits; record pre-existing failures. Write a failing regression test for each behavior change and verify it after implementation.
3. Keep the three MCP tool names and supported command behavior unless a change explicitly removes or revises it. Keep changes scoped, avoid generic wrappers and unnecessary dependencies.
4. Use temporary directories/fixtures; no real project graphs, AI providers, or user home writes in tests.
5. For every sprint run `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --all-targets` (bench targets may execute; use `cargo test` plus `cargo bench --no-run` if benchmark execution is impractical and record the reason). No new warnings, ignored failures or unverified checkboxes. Run the focused commands in tasks.md.
6. Validate the OpenSpec change using `openspec validate <change-id> --strict`. When the change is implemented and verified, sync/archive it using the installed OpenSpec CLI; do not archive unimplemented changes.
7. Document compatibility changes under Unreleased in CHANGELOG.md, update user-facing docs/skill, and record exact commands/results and commit SHA in the sprint completion report.

No implementation has been performed by this planning commit. The repo had no existing OpenSpec capability specs; the changes introduce new normative capability deltas (ADDED), which are synced only after implementation. The existing Cargo package and runtime code remain unchanged; master remains the default branch.
