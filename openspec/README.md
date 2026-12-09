# KG implementation roadmap — active OpenSpec changes

Planning baseline: master at e0c0ae2 (2026-12-08); TUI and search extension based on 46557cd (2026-12-09), refined after review of a295c98. Sprints 1–6 were archived on 2026-12-07; audit found outstanding defects and a failed required Windows CI job ([run 47913867217](https://github.com/nnar1o/kg/actions/runs/47913867217)). Archived status is not release readiness. Do not reopen archived changes; use new deltas against openspec/specs.

## Product scope

KG is a deterministic local knowledge graph. Keep explicit CRUD, facts, notes, relations, schema validation, KQL, SCL, deterministic lexical retrieval, manual imports/exports, temporal history, three-tool MCP, Rust API, existing storage, TUI and imported vectors. AI clients decide what to acquire and interpret. No repository crawler, automatic symbol/document indexing, feedback learning, FUSE, Python/TypeScript SDK or embedded LLM/provider calls.

## Active sequential sprints

| Sprint | Change | Priority | Dependency | Exit |
| --- | --- | --- | --- | --- |
| 7 | [fix-data-integrity](changes/fix-data-integrity/proposal.md) | P0 | archived baseline | lossless graphs, snapshot/build-aware index, validated migration, storage outcomes |
| 8 | [complete-verification-gates](changes/complete-verification-gates/proposal.md) | P0 | 7 | green platform CI, actual review acceptance, accurate docs |
| 9 | [complete-typed-api](changes/archive/2026-12-09-complete-typed-api/proposal.md) | P1 | 8 | typed results, commit warnings, exact shared search contract, paging and explanations — archived 2026-12-09 |
| 10 | [optimize-retrieval-performance](changes/optimize-retrieval-performance/proposal.md) | P1 | 9 | measured speedup and reusable read-only snapshot search session |
| 11 | [evaluate-agent-memory-quality](changes/evaluate-agent-memory-quality/proposal.md) | P1 | 10 | frozen ranked and explicit search corpora, quality and context-size gate |
| 12 | [modernize-knowledge-explorer](changes/modernize-knowledge-explorer/proposal.md) | P1 | 11 | read-only TUI, scored search, filters, node and relation navigation |
| 13 | [prepare-stable-release](changes/prepare-stable-release/proposal.md) | P2 | 12 | verified release candidate including TUI, no automatic publication |

Sprints 7–8, 10–13 are proposed or in progress; sprint 9 (complete-typed-api) is implemented and archived 2026-12-09. Sprint 7 starts with the known Windows compilation fix so a red platform gate is not carried through the sequence. Each change is one sprint; parallelize only independent leaf stories with explicit shared-file ownership. Integrate and verify before starting the next sprint.

## Historical sprints (archived)

- 1. [simplify-core-scope](changes/archive/2026-12-07-simplify-core-scope/proposal.md) — archived 2026-12-07
- 2. [harden-graph-persistence](changes/archive/2026-12-07-harden-graph-persistence/proposal.md) — archived 2026-12-07
- 3. [unify-application-api](changes/archive/2026-12-07-unify-application-api/proposal.md) — archived 2026-12-07
- 4. [improve-deterministic-retrieval](changes/archive/2026-12-07-improve-deterministic-retrieval/proposal.md) — archived 2026-12-07
- 5. [add-knowledge-review](changes/archive/2026-12-07-add-knowledge-review/proposal.md) — archived 2026-12-07
- 6. [verify-agent-workflows](changes/archive/2026-12-07-verify-agent-workflows/proposal.md) — archived 2026-12-07
- 9. [complete-typed-api](changes/archive/2026-12-09-complete-typed-api/proposal.md) — archived 2026-12-09

## Mandatory workflow and completion gate

1. Read the selected proposal/design/tasks/deltas and inspect current affected code. Do not implement later changes early. Run baseline before edits; record pre-existing failures; add failing regression tests first.
2. Preserve three MCP tool names and supported command behavior unless explicitly revised. No silent loss of knowledge, hidden rewrites, weakened tests, generic wrappers or unnecessary dependencies. Use isolated temporary workspaces and deterministic fixtures, no real user data.
3. Run focused tests plus `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `cargo bench --locked --no-run`. Run measured benchmarks when required by change. Record versions, actual output/test counts and commit. Required CI Linux/macOS/Windows, lint/fmt and bench jobs (plus real Linux TUI PTY job starting sprint 12) must pass for implementation candidate; record platform-specific unsupported scenarios and rationale, not blanket skips. A failed gate is incomplete, not archived success.
4. Run `openspec validate <change-id> --strict` and `openspec validate --all --strict` before closing. Record CLI version, exact output; if not installed, obtain it according to project tooling or mark validation unverified. Sync deltas and archive only verified implementation; update active roadmap in the same completion change, preserve historical records. Check final master CI; if it fails, do not declare verified.
5. Update README, skill/help, current docs and Unreleased changelog for user-visible changes; record acceptance evidence and remaining limits in change directory. No version bump before sprint 13, no tag or registry publication without separate authorization.

Audit findings are grounded in current source and the actual CI log. Concurrency risks require deterministic reproductions. Performance and quality thresholds in changes 10/11 are proposed engineering acceptance targets, not existing measured guarantees. Planning changes do not modify runtime or certify release readiness.


## Shared search/TUI implementation boundary

Read [search-contract.md](changes/archive/2026-12-09-complete-typed-api/search-contract.md) before search/TUI work. Sprint 7 verifies index build identity; sprint 9 freezes API and oracle; sprint 10 measures reusable session and evidence; sprint 11 verifies frozen corpus; sprint 12 implements bounded page reuse, lazy diagnostics and mandatory Linux real terminal acceptance; sprint 13 verifies actual release binary. No new sprint. Split shared-file changes through one integration owner. Keep ordinary ranked behavior compatible; strict technical tokens and rule-only origins are explicit opt-in behavior.
