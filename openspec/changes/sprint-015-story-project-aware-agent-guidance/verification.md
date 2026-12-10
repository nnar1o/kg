# Verification: sprint-015-story-project-aware-agent-guidance

Date: 2026-12-10
Baseline: `a4a279c` (master, sprint 014 closed)
Candidate: branch `sprint-015-story-project-aware-agent-guidance`, implementation
commit `6d6c817`

## Delivered

- `docs/agents-kg-template.md`: 250-word operational block (project/host/general
  routing, typed first lookup, retry bound, current-source verification,
  explicit durable-write policy), copyable default and explicit-graph calls,
  project override, delegated review/subagent prompt.
- Updated `skills/kg/SKILL.md`, `README.md`, `docs/getting-started.md`,
  `docs/mcp.md`, `docs/troubleshooting.md`, `docs/ai-prompt-graph-from-docs.md`,
  `docs/build-graph-from-docs.md`, `CHANGELOG.md`.
- Updated generated guidance: `src/init.rs` (`kg init --target mcp`), both
  `src/bin/kg-mcp.rs` prompts, and MCP server instructions. Routine schema,
  help, stats and list-graphs discovery is no longer presented as mandatory.
- `src/mcp/read.rs`: typed `kg_find`/`kg_get` missing-graph errors now carry
  the same bounded graph-name hints as the script path, so one explicit repair
  from real hints is possible without guessing.
- New fixture `tests/fixtures/agent-workflows/guidance-contract.json` and seven
  scripted cases in `tests/agent_workflows.rs`.

## Scripted contract coverage (not live LLM compliance)

`cargo test --test agent_workflows` -> 18 passed, 0 failed.

New cases:

- project/host/general routing to the matching graph; wrong graph does not
  satisfy the query;
- successful no-match and one reformulation; no-memory fixture expects zero
  calls;
- missing-graph repair from returned bounded hints with one corrected call;
- deterministic failure with `error.reason`/`error.recovery` and one corrected,
  persisted mutation;
- delegated review template includes current-source/diff verification, no
  speculative writes, and the scripted review leaves graph bytes unchanged;
- generated `kg init --target mcp`, initialized server version, `tools/list`,
  server instructions and workflow prompt are registered and route domains;
  copyable template calls are valid JSON for registered tools with required
  fields;
- cross-session typed create, note add and full read in an independent session.

Live model compliance remains out of scope for this change and is evaluated in
sprint 017, as the design requires.

## Shared roadmap gate

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --locked --all-targets -- -D warnings` | passed, no warnings |
| `cargo test --locked` | passed=699 failed=0 ignored=1 (pre-existing ignored `hold_lock_helper`) |
| `cargo bench --locked --no-run` | compiled all bench executables |
| `cargo test --test mcp_integration` | 17 passed, 0 failed |
| `openspec validate sprint-015-story-project-aware-agent-guidance --strict` | valid, exit 0 (requirement shortened below 500 characters) |
| `openspec validate --all --strict` | 8 passed, 4 failed; all failures are pre-existing long-requirement warnings in untouched sprint-015 bounded-read, sprint-016 and sprint-017 changes |

`openspec --version`: 2.2.0

## Obsolete-guidance checks

- No active instruction starts with `kg_schema` or requires schema/stats/help
  before a routine read.
- `kg_command` appears only in the migration section and the troubleshooting
  note that identifies an old running binary; canonical CLI grammar and legacy
  storage notes are preserved.
- No active instruction claims adaptive feedback, learning, automatic graph
  routing or automatic indexing; the text states those are absent.
- Troubleshooting now covers executable path, `serverInfo.version` from
  `initialize`, `tools/list` inventory and client restart after upgrade.

## Open item: task 1.4 budget coordination — BLOCKED

Task 1.4 requires coordinating these docs **after both sprint-015 response
budget stories integrate**. At the time of this verification:

- `sprint-015-story-bounded-read-responses` and
  `sprint-015-story-bounded-script-responses` are still in progress on their own
  branches (uncommitted work, no merge to `master`);
- `docs/mcp.md` still contains the accurate current-branch statement "No
  `budget_bytes` in sprint 014", and the `kg_find`/`kg_get` parameter and
  `response_mode:legacy` documentation does not yet describe the budget
  contract.

Writing those statements now would document behavior that is not implemented
in this branch, so task 1.4 is intentionally left unchecked. `sprint-015-story-
bounded-read-responses` has committed code (`1703a8a`) but not merged; its
rewrite of `src/mcp/read.rs` does not retain this branch's typed missing-graph
hint enrichment, so that behavior must be re-applied during integration and
covered by the existing `guidance_repairs_a_missing_graph_once_from_valid_hints`
case. Once the two budget stories merge, the integration owner must:

1. update `docs/mcp.md` typed-read parameters (default 1200/3000-byte budgets,
   `budget_bytes` bounds, omission/`next_offset` semantics, full detail and
   explicit legacy mode);
2. reconcile `skills/kg/SKILL.md` and the compact script/help/schema statements
   with the merged budget behavior;
3. rerun `cargo test --test agent_workflows`, `cargo test --test mcp_integration`
   and the full roadmap gate, then check the task 1.4 box.

All other 1.4 checks are complete and recorded above.
