# Evidence: sprint-014-story-actionable-mcp-errors

Baseline: master `97e6233`. Worktree branch
`change/sprint-014-story-actionable-mcp-errors`.

## TDD red phase (task 1.1)

`cargo test --test mcp_error_recovery` before implementation:
7 failed / 3 passed. Failures reproduced the reported classes, e.g.
`find fridge --bogus` surfaced canonical `unrecognized subcommand 'fridge'`,
unquoted `find smart fridge` failed as `unrecognized subcommand 'smart'`,
and semantic errors carried no `reason`/`recovery`.

## Implementation (tasks 1.2–1.3)

- `src/scl.rs`: new `invalid_syntax` category; recognized-verb unknown
  flags, malformed quoting and unsupported forms are typed SCL errors
  (missing arguments are `missing_required_field`); unquoted multiword
  `find` joins barewords up to the first flag as literal query text; bare
  `list` / `list <options>` still signals canonical fallback.
- `src/mcp/script.rs`: removed the `UNKNOWN_VERB` fallthrough swallow —
  only `Ok(None)` (unrecognized first token) reaches canonical parsing.
  `StepError` gained additive `reason`/`recovery`; graph hints are bounded
  (max 8 names, recovery serialized ≤ 512 bytes) and never select a graph.
  Unsupported `graph use <name>` / `graph stats` forms return
  `invalid_argument` + `unsupported_command` with one valid example call.
- `src/app/contract.rs`: `ErrorReason` (9 values), `RecoveryAction` (6),
  bounded `Recovery`, and typed `AppError` constructors
  (`graph_not_found`, `node_not_found`, `duplicate_id`,
  `durability_uncertain`, enriched `graph_required`). Stable error codes
  and CLI exit semantics unchanged.
- Typed call sites: graph resolution (`src/lib.rs`, `src/search/session.rs`)
  → `graph_not_found`; node lookups (`src/ops.rs`,
  `src/app/graph_node_edge.rs`, session, note build) → `node_not_found`;
  duplicate node writes → `duplicate_id`; clap parse failures in
  `run_typed` → `invalid_syntax` / `unsupported_command` by error kind.
- Docs: `docs/mcp.md` reason/recovery table and `kg_command`/`kg_node_add`
  migration (tools are not reintroduced); `docs/scl.md` category update.

## Verification (tasks 1.3–1.4)

- `cargo test --test mcp_error_recovery` — 10/10 passed (real stdio:
  invalid flag, missing fields, malformed quotes, multiword/SQL-like find,
  absent graph vs node with hints, canonical fallback, no-match success,
  unsupported forms, removed `kg_command`, protocol vs semantic errors,
  one-step recovery, strict/best_effort, duplicate conflict; graph bytes
  unchanged after invalid inputs).
- `cargo test --test scl --test mcp_integration --test application_contract`
  — all passed (21 + 17 + 16).
- `task gate` — fmt check OK, `cargo clippy --all-targets -- -D warnings`
  exit 0, `cargo test --all-targets` exit 0 (every suite `ok`, 0 failed;
  1 pre-existing ignored).
- `openspec validate sprint-014-story-actionable-mcp-errors --strict` — valid.

Sibling coordination: sprint-014 siblings (graph-discovery, typed-read,
typed-node-add, default-graph) are not yet implemented on this baseline.
Integration points used here are additive and compatible: stable error
codes preserved, graph hints reuse the existing `discover_graph_names`
inventory (graph-discovery may later swap in its backend-aware inventory),
and typed read/write step payloads are unchanged.
