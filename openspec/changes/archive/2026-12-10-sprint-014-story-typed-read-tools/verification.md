# Verification: sprint-014-story-typed-read-tools

Implementation commits (branch `sprint-014-story-typed-read-tools`):

- `0433426` feat(mcp): typed kg_find/kg_get reads on shared search boundary
- `0cc8357` merge master (9286e22: default-graph + typed-node-add integrated;
  exact six-tool enumeration coordinated here)

Gate run after the merge commit `0cc8357`, when kg_find/kg_get resolve the
graph through the shared startup instance-default machinery
(`--graph` > `KG_DEFAULT_GRAPH` > nearest `.kg.toml` `default_graph`).

## Shared roadmap gate results

| Command | Result |
|---|---|
| `task gate` (fmt check + clippy `-D warnings` + `cargo test --all-targets`) | exit 0 |
| `cargo bench --locked --no-run` | exit 0, compiled all bench executables |
| `cargo test --locked --lib --test search_contract --test agent_workflows` | 353 + 14 + 11 passed |
| `cargo test --locked --test mcp_read_tools --test mcp_integration --test application_contract --test mcp_error_recovery --test mcp_node_add --test mcp_default_graph` | all passed (mcp_read_tools: 17) |

Notes:

- `openspec validate sprint-014-story-typed-read-tools --strict`: valid
  (re-run at commit time; see tasks commit).
- `openspec validate --all --strict` keeps pre-existing long-requirement
  failures in untouched sprint-015/016/017 changes; not caused by this change.

## Scenario coverage (tests/mcp_read_tools.rs, 17 stdio tests + unit tests)

- tools/list exact six names and kg_find/kg_get schemas (required
  query/id, no `budget_bytes`, default-graph documented): covered.
- One-call find/get via env default, `.kg.toml` default, explicit
  override beating the default: covered.
- Missing graph (`graph_required`), missing explicit graph (`not_found`):
  covered, no mutation.
- Blank/oversized query, limit 0/21/-1, negative offset, bogus
  match/detail, blank graph: `invalid_argument`: covered.
- Wrong types and unknown fields rejected; graph survives: covered.
- Literal quotes/semicolons/newlines/`--limit` inside query never execute;
  graph bytes preserved exactly: covered.
- Legitimate no matches = success `hits:[]`; missing ID = `not_found`
  (`reason: node_not_found`): covered.
- Deterministic paging walk equals unpaged order; beyond-end is empty
  success: covered.
- Ranked ordered IDs/scores and explicit modes (any/all/phrase/exact-id)
  parity with CLI at equivalent settings, incl. `include_features`:
  covered.
- Compact vs full get detail (facts cap 2 + truncated, aliases, sources,
  notes, incident relations): covered.
- Repeated search/get byte-identical; no implicit schema/help calls;
  legacy kg/kg_help/kg_schema shapes unchanged: covered.
- SCL: unquoted multiword == quoted, `search` alias, unicode multiword,
  quoted leading-hyphen literal, actionable unknown-flag/missing-value/
  flag-first errors, canonical multi-query unchanged: covered.

## Archive status

NOT archived and delta NOT synced yet, per task 1.5 ("archive only after
gate") and openspec/README.md sprint-014 sequencing: archive + sync all
sprint-014 story deltas together after the shared sprint gate. At gate
time here: default-graph and typed-node-add already on master,
actionable-mcp-errors archived earlier; remaining sprint-014 stories
follow their own gate evidence.
