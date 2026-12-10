# Verification: sprint-015-story-project-aware-agent-guidance

Date: 2026-12-10
Baseline: `a4a279c` (master, sprint 014 closed)
Candidate: branch `sprint-015-story-project-aware-agent-guidance`
Guidance commits: `6d6c817`, `7ec8476`
Integration merges: `d99857b` (master with bounded typed reads), `c8208cd`
(bounded script responses). Budget commits: `1703a8a`/`bc8a3ba` and `c12328f`.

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
- `src/mcp/read.rs`: typed `kg_find`/`kg_get` missing-graph errors carry the
  same bounded graph-name hints as the script path, so one explicit repair
  from real hints is possible without guessing.
- New fixture `tests/fixtures/agent-workflows/guidance-contract.json` and seven
  scripted cases in `tests/agent_workflows.rs`.

## Budget integration (task 1.4)

Both sprint-015 response-budget stories are integrated:

- `sprint-015-story-bounded-read-responses` merged from `master`: typed reads
  take `budget_bytes` (512..=16384; defaults 1200/3000), report omission and
  `next_offset`, and keep full `detail` plus explicit legacy script access.
- `sprint-015-story-bounded-script-responses` merged at `c12328f`: `kg`,
  `kg_help` and `kg_schema` default to compact responses with 4096/2048-byte
  budgets, `response_mode: "legacy"` and preserved receipts.
- `docs/mcp.md` now documents both budget contracts, `budget_bytes` bounds,
  omission semantics, compact/legacy behavior and the absence of token counts.
  The stale typed-read claim that the script runner was "unchanged by the
  typed-read budgets" was replaced with the merged compact/legacy contract.
- `skills/kg/SKILL.md` lists the typed-read `budget_bytes` parameters and the
  compact/legacy defaults; `CHANGELOG.md` carries both stories' entries.
- Merge conflicts were resolved in `CHANGELOG.md`, `tests/context_size.rs` and
  `src/mcp/read.rs`; the typed missing-graph hint enrichment is preserved on
  top of the new budgeted error path, and both context-size suites are kept.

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
| `cargo test --locked` | passed=732 failed=0 ignored=1 (pre-existing ignored `hold_lock_helper`) |
| `cargo bench --locked --no-run` | compiled all bench executables |
| `cargo test --test agent_workflows` | 18 passed, 0 failed |
| `cargo test --test mcp_integration` | 17 passed, 0 failed |
| `cargo test --test mcp_read_tools` | 25 passed, 0 failed |
| `cargo test --test mcp_script_budget` | 4 passed, 0 failed |
| `cargo test --test context_size` | 14 passed, 0 failed |
| `openspec validate sprint-015-story-project-aware-agent-guidance --strict` | valid, exit 0 |
| `openspec validate --all --strict` | 9 passed, 3 failed; all failures are pre-existing long-requirement warnings in untouched sprint-016 and sprint-017 changes |

`openspec --version`: 2.2.0

## Obsolete-guidance checks

- No active instruction starts with `kg_schema` or requires schema/stats/help
  before a routine read.
- No active text claims "No budget_bytes" or that the script runner is
  unaffected by response budgets.
- `kg_command` appears only in the migration section and the troubleshooting
  note that identifies an old running binary; canonical CLI grammar and legacy
  storage notes are preserved.
- No active instruction claims adaptive feedback, learning, automatic graph
  routing or automatic indexing; the text states those are absent. Historical
  archive task notes are not active guidance.
- Troubleshooting covers executable path, `serverInfo.version` from
  `initialize`, `tools/list` inventory and client restart after upgrade.

## Result

All four tasks are complete. The guidance, generated prompts, docs and scripted
acceptance are verified against the merged sprint-015 budget contract. The
remaining `openspec validate --all --strict` failures belong to unrelated,
untouched sprint-016/sprint-017 changes.
