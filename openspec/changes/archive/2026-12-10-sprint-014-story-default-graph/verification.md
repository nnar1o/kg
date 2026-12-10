# Verification: sprint-014-story-default-graph

Implementation commits (on master, from baseline `17c00e3`):

- `0d8979f` feat(mcp): resolve configured instance default graph at startup
- `3138dd4` test(mcp): stdio coverage for configured default graph
- `8998482` test(mcp): verify no regressions in existing suites
- `f4c7770` docs(mcp): document configured instance default graph

Gate run at candidate `e6472da` (includes merged sprint-014 typed-node-add;
gate-evidence commit on top contains this file, the spec-text fix, and the
roadmap update).

## Shared roadmap gate results

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0, clean |
| `cargo clippy --locked --all-targets -- -D warnings` | passed, no warnings (48.38s) |
| `cargo test --locked` | passed=643 failed=0 ignored=1 (1 pre-existing ignored `hold_lock_helper` in persistence_hardening) |
| `cargo bench --locked --no-run` | compiled all bench executables |
| `openspec validate sprint-014-story-default-graph --strict` | valid, exit 0 |
| `openspec validate --all --strict` | 12 passed, 5 failed (17 items) |

`openspec --version`: 2.2.0

Notes:

- Initial strict validation of this change failed on the >500-character
  requirement warning; requirement text was shortened and the
  configuration-priority / invalid-selection detail moved into scenarios.
  Re-validated: valid.
- The 5 `validate --all` failures are pre-existing long-requirement warnings
  in untouched sprint-015/016/017 changes
  (`sprint-015-story-bounded-read-responses`,
  `sprint-015-story-project-aware-agent-guidance`,
  `sprint-016-story-precise-agent-retrieval`,
  `sprint-017-story-agent-effectiveness-benchmark`,
  `sprint-017-story-local-usage-analysis`). Not caused by this change.

## Scenario coverage (tests/mcp_default_graph.rs, 15 tests + unit tests)

- Temporary canonical override, use scope, per-line override: covered.
- Missing graph with no default: `graph_required`, no mutation: covered.
- Configured default + next-request isolation: covered.
- Env-only default without config: covered.
- No fallback on missing selection: `not_found`, no other graph mutated: covered.
- Global list/create with and without a valid default: covered.
- Startup priority `--graph` > `KG_DEFAULT_GRAPH` > nearest `.kg.toml`
  `default_graph`, HOME host vs nested project shadowing: covered.
- Blank/invalid startup values and malformed consulted config fail startup
  on stderr with empty stdout; env/flag bypass malformed config: covered.
- Strict stops at the failing step; best_effort continues: covered.

## Archive status

Archived + synced 2026-12-10 at sprint-014 closeout (merge `620f341`):
typed-read-tools and graph-discovery merged to master, conflicts resolved
(shared inventory in `discover_graph_names`, `Box<Recovery>` in read DTO),
full `cargo test --locked` green, then this change and graph-discovery
archived with spec sync via `openspec archive`.
