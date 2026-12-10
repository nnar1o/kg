# Verification evidence: sprint-017-story-agent-effectiveness-benchmark

Worktree branch `sprint-017-agent-effectiveness-benchmark`, base `c947654`.
Implementation commit `5f39876` (tasks 1.1–1.4); this file records 1.5/1.6.

## Offline gates (all run 2026-12-10, local)

- `task bench:agent` — PASS. 23 Python harness unit tests OK, including:
  manifest shape (15 cases: 3 debugging, 3 architecture, 3 feature,
  3 host-general, 3 no-memory; 2 two-session cases, one project one host),
  fixture-hash tamper/duplicate/missing-oracle rejection, seed-evidence
  equivalence for the no-KG arm, stale/absent-graph cases, grader,
  null-denominator and incomplete-pair handling, seeded-order
  determinism, redaction, mock end-to-end for all 15 cases
  (30 runs, 15 complete pairs), multi-session durable write/reuse,
  timeout/nonzero/malformed/missing-usage/no-match/wrong-graph/
  identical-retry injection, report determinism except measured timing,
  dry-run, and OpenCode adapter event parsing (usage extraction,
  reasoning exclusion, missing usage marked not inferred).
- `cargo fmt --all -- --check` — PASS.
- `cargo clippy --locked --all-targets -- -D warnings` — PASS.
- `cargo test --locked` — PASS (all suites green; 1 pre-existing ignored).
  Note: `context_size` writes evidence under `manifest/target/`; first
  run with a redirected `CARGO_TARGET_DIR` failed on the missing dir
  (environment artifact, not a code failure); re-run with the dir present
  passed as part of the full suite above.
- `cargo bench --locked --no-run` — PASS.
- `openspec validate sprint-017-story-agent-effectiveness-benchmark --strict`
  — PASS after shortening the >500-char requirement paragraph (scenarios
  unchanged). `openspec validate --all --strict` still fails only on the
  sibling change `sprint-017-story-local-usage-analysis` with the same
  pre-existing long-requirement warning (out of scope for this change).
- No private data tracked: benchmark outputs live under the gitignored
  `tests/agent-effectiveness/out/`; fixtures contain no absolute user
  paths (asserted by test).

## Live evaluation (task 1.6): NOT_RUN

No explicit authorization or provider budget was given for a paid live
run, so no live evaluation was executed and no provider cost incurred.
Mock/offline results are harness evidence only and are reported
`live_status: NOT_RUN` (never LIVE_PROVEN).

Exact live command and prerequisites (authenticated OpenCode, built
`kg-mcp`, ≥3 paired repeats, same model per arm):

```bash
python3 tests/agent-effectiveness/run.py \
  --manifest tests/agent-effectiveness/cases/manifest.json --live \
  --agent-command-json '["python3","<abs>/opencode_adapter.py"]' \
  --kg-binary '<abs path to kg-mcp>' --model provider/model \
  --repeats 3 --timeout-seconds 600 --seed 1 \
  --out tests/agent-effectiveness/out/live-local
```

Full interpretation/thresholds: `docs/agent-effectiveness.md`.

## Limitations / critical reflection

- The OpenCode adapter is unit-tested against synthetic event fixtures;
  its live MCP wiring (workspace `.kg.toml`/`opencode.json`) and token
  usage exposure are unverified against a real provider run. If usage
  is absent, reports correctly stay `LIVE_NOT_PROVEN`.
- The mock adapter's KG write is simulated through the copied graph
  fixture; the runner credits a committed write only when the graph
  hash actually changes. Mock results must never be quoted as
  effectiveness evidence.
- Fixtures are deliberately small/synthetic; paired token deltas at
  this scale say nothing about real-world savings.
- The kg-mcp knowledge graph reachable in this session belongs to a
  different project (Orchwarden), so no nodes were added there for this
  change; this file is the durable evidence record.
