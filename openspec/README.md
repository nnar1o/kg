# KG implementation roadmap — active OpenSpec changes

Planning baseline: master at e0c0ae2 (2026-12-08); TUI and search extension based on 46557cd (2026-12-09), refined after review of a295c98. Sprints 1–6 were archived on 2026-12-07; audit found outstanding defects and a failed required Windows CI job ([run 47913867217](https://github.com/nnar1o/kg/actions/runs/47913867217)). Archived status is not release readiness. Do not reopen archived changes; use new deltas against openspec/specs.

## Product scope

KG is a deterministic local knowledge graph. Keep explicit CRUD, facts, notes, relations, schema validation, KQL, SCL, deterministic lexical retrieval, manual imports/exports, temporal history, MCP (three existing tools plus the explicitly planned typed read tools), Rust API, existing storage, TUI and imported vectors. AI clients decide what to acquire and interpret. No repository crawler, automatic symbol/document indexing, feedback learning, FUSE, Python/TypeScript SDK or embedded LLM/provider calls.

## Active sequential sprints

Planning baseline for the next cycle: master a1a70eb (2026-12-10). The supplied OpenCode session summary is external observational evidence, not a verified benchmark. The four sprints below are sequential; independent work within a sprint may be developed in parallel but integration and completion gates are mandatory. All IDs use sprint-NNN-story-<name>; continue numbering after archived sprint 13.

| Sprint | Active change | Dependency / integration |
|---|---|---|
| 014 | [sprint-014-story-default-graph](changes/sprint-014-story-default-graph/proposal.md) | Scope/config owner; starts sprint 014 |
| 014 | [sprint-014-story-typed-read-tools](changes/sprint-014-story-typed-read-tools/proposal.md) | Parallel DTO/tests; integrate after default-graph |
| 015 | [sprint-015-story-bounded-read-responses](changes/sprint-015-story-bounded-read-responses/proposal.md) | After sprint 014; response owner |
| 015 | [sprint-015-story-project-aware-agent-guidance](changes/sprint-015-story-project-aware-agent-guidance/proposal.md) | Parallel docs/workflow tests; integrate after bounded responses |
| 016 | [sprint-016-story-precise-agent-retrieval](changes/sprint-016-story-precise-agent-retrieval/proposal.md) | After sprint 015; freeze independent oracle before tuning |
| 017 | [sprint-017-story-agent-effectiveness-benchmark](changes/sprint-017-story-agent-effectiveness-benchmark/proposal.md) | After sprint 016; offline gate mandatory; live explicitly opt-in |

### Cycle-wide integration and acceptance

- Implement every story's tests first. No later sprint may start until all predecessor stories pass the shared sprint gate. A single integration owner resolves shared server/docs changes; do not independently change shared contracts in parallel. Before archiving sprint 014, sync its typed-read requirement; sprint 016 adds the default agent profile as a separate requirement after sprint 014 and sprint 015 are complete.
- Proposed engineering targets are not measured facts: configured graph_required=0, typed read caps 1200/3000 serialized result bytes, new profile corpus gates, and actual paired agent experiment. No claim of live effectiveness until measured. Keep old offline retrieval and persistence gates.
- Direct commits for planning only; implementation must record exact test/CI evidence. No new scanners, adaptive ranking, provider calls in production, FUSE, SDKs or data migration. Preserve legacy scripts/CLI and the read-only TUI default ranked behavior.

## Historical sprints (archived)

- 1. [simplify-core-scope](changes/archive/2026-12-07-simplify-core-scope/proposal.md) — archived 2026-12-07
- 2. [harden-graph-persistence](changes/archive/2026-12-07-harden-graph-persistence/proposal.md) — archived 2026-12-07
- 3. [unify-application-api](changes/archive/2026-12-07-unify-application-api/proposal.md) — archived 2026-12-07
- 4. [improve-deterministic-retrieval](changes/archive/2026-12-07-improve-deterministic-retrieval/proposal.md) — archived 2026-12-07
- 5. [add-knowledge-review](changes/archive/2026-12-07-add-knowledge-review/proposal.md) — archived 2026-12-07
- 6. [verify-agent-workflows](changes/archive/2026-12-07-verify-agent-workflows/proposal.md) — archived 2026-12-07
- 7. [fix-data-integrity](changes/archive/2026-12-10-fix-data-integrity/proposal.md) — archived 2026-12-10
- 8. [complete-verification-gates](changes/archive/2026-12-10-complete-verification-gates/proposal.md) — archived 2026-12-10
- 9. [complete-typed-api](changes/archive/2026-12-09-complete-typed-api/proposal.md) — archived 2026-12-09
- 10. [optimize-retrieval-performance](changes/archive/2026-12-10-optimize-retrieval-performance/proposal.md) — archived 2026-12-10
- 11. [evaluate-agent-memory-quality](changes/archive/2026-12-10-evaluate-agent-memory-quality/proposal.md) — archived 2026-12-10
- 12. [modernize-knowledge-explorer](changes/archive/2026-12-10-modernize-knowledge-explorer/proposal.md) — archived 2026-12-10
- 13. [prepare-stable-release](changes/archive/2026-12-10-prepare-stable-release/proposal.md) — archived 2026-12-10

## Mandatory workflow and completion gate

1. Read the selected proposal/design/tasks/deltas and inspect current affected code. Do not implement later changes early. Run baseline before edits; record pre-existing failures; add failing regression tests first.
2. Preserve three MCP tool names and supported command behavior unless explicitly revised. No silent loss of knowledge, hidden rewrites, weakened tests, generic wrappers or unnecessary dependencies. Use isolated temporary workspaces and deterministic fixtures, no real user data.
3. Run focused tests plus `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `cargo bench --locked --no-run`. Run measured benchmarks when required by change. Record versions, actual output/test counts and commit. Required CI Linux/macOS/Windows, lint/fmt and bench jobs (plus real Linux TUI PTY job starting sprint 12) must pass for implementation candidate; record platform-specific unsupported scenarios and rationale, not blanket skips. A failed gate is incomplete, not archived success.
4. Run `openspec validate <change-id> --strict` and `openspec validate --all --strict` before closing. Record CLI version, exact output; if not installed, obtain it according to project tooling or mark validation unverified. Sync deltas and archive only verified implementation; update active roadmap in the same completion change, preserve historical records. Check final master CI; if it fails, do not declare verified.
5. Update README, skill/help, current docs and Unreleased changelog for user-visible changes; record acceptance evidence and remaining limits in change directory. No version bump, tag or registry publication in sprints 014–017 without separate authorization.

Audit findings are grounded in current source and the actual CI log. Concurrency risks require deterministic reproductions. Performance and quality thresholds in changes 10/11 are proposed engineering acceptance targets, not existing measured guarantees. Planning changes do not modify runtime or certify release readiness.


## Shared search/TUI implementation boundary

Read [search-contract.md](changes/archive/2026-12-09-complete-typed-api/search-contract.md) before search/TUI work. Sprint 7 verifies index build identity; sprint 9 freezes API and oracle; sprint 10 measures reusable session and evidence; sprint 11 verifies frozen corpus; sprint 12 implements bounded page reuse, lazy diagnostics and mandatory Linux real terminal acceptance; sprint 13 verifies actual release binary. Those earlier changes are historical; sprints 014–017 are the active deltas. Split shared-file changes through one integration owner. Keep ordinary ranked behavior compatible; strict technical tokens and rule-only origins are explicit opt-in behavior.
