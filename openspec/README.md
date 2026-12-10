# KG implementation roadmap — active OpenSpec changes

Planning baseline: master at e0c0ae2 (2026-12-08); TUI and search extension based on 46557cd (2026-12-09), refined after review of a295c98. Sprints 1–6 were archived on 2026-12-07; audit found outstanding defects and a failed required Windows CI job ([run 47913867217](https://github.com/nnar1o/kg/actions/runs/47913867217)). Archived status is not release readiness. Do not reopen archived changes; use new deltas against openspec/specs.

## Product scope

KG is a deterministic local knowledge graph. Keep explicit CRUD, facts, notes, relations, schema validation, KQL, SCL, deterministic lexical retrieval, manual imports/exports, temporal history, MCP (three existing tools plus the explicitly planned typed read and node-creation tools), Rust API, existing storage, TUI and imported vectors. AI clients decide what to acquire and interpret. No repository crawler, automatic symbol/document indexing, feedback learning, FUSE, Python/TypeScript SDK or embedded LLM/provider calls.

## Active sequential sprints

Planning baseline for the next cycle: master a1a70eb (2026-12-10). The supplied OpenCode session summaries (updated 2026-12-10) are external observational evidence, not a verified benchmark. The updated summary reports 73/230 erroneous calls, 0/6 historical kg_node_add success, 12 graph_required failures, 9/12 notes reused, one 309k-character session (47%) and ~16% help/schema share. It corrects the earlier assumption: host/general graphs provide useful cross-session memory. The complete report additionally distinguishes 29 NOT_FOUND, 26 PARSE, 12 GRAPH_REQUIRED, four MISSING_FIELD and two OTHER errors, 45 same-tool retries, 188/230 calls from HOME, and 24/24 project plus 44/46 non-project successful nonempty reads (heuristic, not relevance). Historical kg_command and kg_node_add protocol errors must not be described as reproduced on current master; both old tools are absent from the current runtime. The raw local report/database were not available to the planning agent; do not treat these observations as measured current-code regressions or a causal effectiveness estimate. The four sprints below are sequential; independent work within a sprint may be developed in parallel but integration and completion gates are mandatory. All IDs use sprint-NNN-story-<name>; continue numbering after archived sprint 13.

| Sprint | Active change | Dependency / integration |
|---|---|---|
| 014 | [sprint-014-story-default-graph](changes/archive/2026-12-10-sprint-014-story-default-graph/proposal.md) | Scope/config owner; starts sprint 014. Implemented (0d8979f..f4c7770); gate passed — see verification.md in archived change. Archived + synced 2026-12-10 at sprint-014 closeout |
| 014 | [sprint-014-story-graph-discovery](changes/archive/2026-12-10-sprint-014-story-graph-discovery/proposal.md) | Parallel inventory/tests; integrate shared scope hints after default-graph. Archived + synced 2026-12-10 at sprint-014 closeout |
| 014 | [sprint-014-story-typed-node-add](changes/sprint-014-story-typed-node-add/proposal.md) | Parallel write DTO/tests; integrate scope and shared dispatcher before sprint gate |
| 014 | [sprint-014-story-typed-read-tools](changes/sprint-014-story-typed-read-tools/proposal.md) | Parallel DTO/tests; integrate after default-graph |
| 014 | [sprint-014-story-actionable-mcp-errors](changes/sprint-014-story-actionable-mcp-errors/proposal.md) | Parallel failure fixtures; integrate parser with typed-read owner and error hints with discovery/write owners |
| 015 | [sprint-015-story-bounded-read-responses](changes/sprint-015-story-bounded-read-responses/proposal.md) | After sprint 014; response owner |
| 015 | [sprint-015-story-bounded-script-responses](changes/sprint-015-story-bounded-script-responses/proposal.md) | Parallel compact script/help/schema; shared serialization integration after typed budgets |
| 015 | [sprint-015-story-project-aware-agent-guidance](changes/sprint-015-story-project-aware-agent-guidance/proposal.md) | Parallel docs/workflow tests; integrate after both budget stories |
| 016 | [sprint-016-story-precise-agent-retrieval](changes/sprint-016-story-precise-agent-retrieval/proposal.md) | After sprint 015; freeze independent oracle before tuning |
| 017 | [sprint-017-story-agent-effectiveness-benchmark](changes/sprint-017-story-agent-effectiveness-benchmark/proposal.md) | After sprint 016; offline gate mandatory; live explicitly opt-in |
| 017 | [sprint-017-story-local-usage-analysis](changes/archive/2026-12-10-sprint-017-story-local-usage-analysis/proposal.md) | Parallel local derived-DB analyzer; synthetic gate passed (16 Python tests, cargo 749), real schema NOT_VERIFIED / real input NOT_RUN — see verification.md in archived change. Archived + synced 2026-12-10 |

### Cycle-wide integration and acceptance

- Implement every story's tests first. No later sprint may start until all predecessor stories pass the shared sprint gate. A single integration owner resolves shared server/docs changes; do not independently change shared contracts in parallel. Sprint 014 final integrated inventory is exactly six tools; its typed-read owner coordinates that invariant with typed-node-add, default-graph and graph-discovery; actionable-mcp-errors integrates recognized SCL parsing and shared error DTOs. Before archiving sprint 014, sync all five story deltas; sprint 016 adds the default agent profile as a separate requirement after sprint 014 and sprint 015 are complete.
- Proposed engineering targets are not measured facts: configured graph_required=0, typed read caps 1200/3000 serialized result bytes, compact script/help/schema read caps 4096/2048/2048 (explicit legacy escape; mandatory write receipt exception), new profile corpus gates, actionable deterministic failure recovery, actual paired agent experiment and local longitudinal usage reporting. No claim of live effectiveness until measured. Observational report is local opt-in tooling over a derived DB, not production telemetry; do not conflate descriptive nonempty output/reuse with relevance or time savings. Keep old offline retrieval and persistence gates.
- Direct commits for planning only; implementation must record exact test/CI evidence. No new scanners, adaptive ranking, provider calls in production, FUSE, SDKs or data migration. Preserve legacy script execution/CLI and explicit legacy MCP response mode, and the read-only TUI default ranked behavior. Use configured project/host/general graphs when relevant; do not hardcode names or auto-route by intent.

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
2. Preserve original three MCP tool names and supported command behavior; add exactly three typed tools per sprint 014, and change default response presentation only as explicitly revised in sprint 015. No silent loss of knowledge, hidden rewrites, weakened tests, generic wrappers or unnecessary dependencies. Use isolated temporary workspaces and deterministic fixtures, no real user data.
3. Run focused tests plus `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `cargo bench --locked --no-run`. Run measured benchmarks when required by change. Record versions, actual output/test counts and commit. Required CI Linux/macOS/Windows, lint/fmt and bench jobs (plus real Linux TUI PTY job starting sprint 12) must pass for implementation candidate; record platform-specific unsupported scenarios and rationale, not blanket skips. A failed gate is incomplete, not archived success.
4. Run `openspec validate <change-id> --strict` and `openspec validate --all --strict` before closing. Record CLI version, exact output; if not installed, obtain it according to project tooling or mark validation unverified. Sync deltas and archive only verified implementation; update active roadmap in the same completion change, preserve historical records. Check final master CI; if it fails, do not declare verified.
5. Update README, skill/help, current docs and Unreleased changelog for user-visible changes; record acceptance evidence and remaining limits in change directory. No version bump, tag or registry publication in sprints 014–017 without separate authorization.

Audit findings are grounded in current source and the actual CI log. Concurrency risks require deterministic reproductions. Performance and quality thresholds in changes 10/11 are proposed engineering acceptance targets, not existing measured guarantees. Planning changes do not modify runtime or certify release readiness.


## Shared search/TUI implementation boundary

Read [search-contract.md](changes/archive/2026-12-09-complete-typed-api/search-contract.md) before search/TUI work. Sprint 7 verifies index build identity; sprint 9 freezes API and oracle; sprint 10 measures reusable session and evidence; sprint 11 verifies frozen corpus; sprint 12 implements bounded page reuse, lazy diagnostics and mandatory Linux real terminal acceptance; sprint 13 verifies actual release binary. Those earlier changes are historical; sprints 014–017 are the active deltas. Split shared-file changes through one integration owner. Keep ordinary ranked behavior compatible; strict technical tokens and rule-only origins are explicit opt-in behavior.
