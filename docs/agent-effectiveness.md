# Agent effectiveness benchmark (paired KG / no-KG)

External, opt-in test tooling under `tests/agent-effectiveness/`. It is
**not** a production feature: the KG runtime never calls providers, and
ordinary CI never runs it live. It compares the same model on identical
synthetic tasks with and without KG (optional third baseline arm with an
older binary), in isolated workspaces, graded by frozen independent
oracles. Offline/mock results prove only that the harness works;
effectiveness is `NOT_RUN` until a real live run passes the thresholds.

## Offline (deterministic, no cost, no network)

```bash
task bench:agent
# equivalently:
python3 -m unittest discover -s tests/agent-effectiveness -p 'test_*.py'
python3 tests/agent-effectiveness/run.py \
  --manifest tests/agent-effectiveness/cases/manifest.json \
  --mock --model fake/model --repeats 1 --timeout-seconds 10 \
  --out tests/agent-effectiveness/out/local
```

`--dry-run` validates the manifest and fixture hashes and prints the
plan (cost is shown as unknown; usage is never estimated):

```bash
python3 tests/agent-effectiveness/run.py \
  --manifest tests/agent-effectiveness/cases/manifest.json --dry-run --mock
```

Outputs (`runs.jsonl`, `summary.json`, `report.md`) go to the chosen
`--out` directory. Raw workspaces stay under `<out>/work/`; the default
local directory `tests/agent-effectiveness/out/` is gitignored. Secrets
and absolute user paths are redacted from persisted artifacts, and only
protocol fields are stored — hidden reasoning is never requested or
saved.

## Adapter protocol

The runner invokes the adapter as an argv array (never a shell) with
cwd = isolated workspace, `HOME`/`TMPDIR` pointed at an isolated dir,
and one request JSON on stdin:

```json
{"prompt": "...", "model": "provider/model", "case_id": "...",
 "run_id": "...", "arm": "kg|nokg|baseline", "repetition": 0,
 "phase": 1, "phases": 1, "seed": 1,
 "mcp_config": {"kg_binary": "/abs/kg-mcp", "graphs_dir": "/abs/.kg-graphs"},
 "timeout_seconds": 600}
```

`mcp_config` is `null` in the no-KG arm (no graphs, no KG binary, no KG
instructions are visible there). The adapter must print exactly one
result JSON object on stdout:

```json
{"status": "ok", "final_answer": "...",
 "usage": {"input_tokens": 0, "output_tokens": 0, "cached_input_tokens": 0},
 "tool_calls": [{"name": "kg_find", "status": "ok|error",
   "error_code": null, "requested_graph": "project",
   "resolved_graph": "project", "arguments": {},
   "response_bytes": 0, "returned_ids": []}],
 "agent_version": "...", "model": "...",
 "mcp_inventory": {"version": "...", "tools": ["..."]}}
```

`usage`, `response_bytes` and `mcp_inventory` may be omitted/null when
the client does not expose them; the report then records them as
missing (null) with a reason — never as zero, never inferred from
characters. A legitimate empty search (successful call, zero hits) is
not an MCP error. Timeouts, non-zero exits and malformed output are
preserved as classified failures, never discarded.

## Live OpenCode run (explicit, operator-initiated, paid)

Prerequisites: OpenCode installed and authenticated
(`opencode --version`, `opencode models`), a built candidate server
(`cargo build --bin kg-mcp`), and an explicit decision to pay provider
cost for `cases × arms × repeats` runs. The bundled adapter was written
against the verified CLI surface (`opencode run --format json -m
<model> --auto`, OpenCode v2.5.1 at implementation time), starts a fresh
session per run, and never passes `--thinking`. For KG arms it writes
`.kg.toml` `[graphs]` aliases and an `opencode.json` MCP entry for the
`--kg-binary` supplied in `mcp_config` (see `docs/mcp.md`).

```bash
python3 tests/agent-effectiveness/run.py \
  --manifest tests/agent-effectiveness/cases/manifest.json \
  --live \
  --agent-command-json '["python3","'<abs path to tests/agent-effectiveness/opencode_adapter.py>'"]' \
  --kg-binary '<abs path to kg-mcp>' \
  --model provider/model \
  --repeats 3 --timeout-seconds 600 --seed 1 \
  --out tests/agent-effectiveness/out/live-local
```

Add `--baseline-kg-binary '<abs path to older kg-mcp>'` for the optional
third arm. Live criteria (design): ≥3 paired repeats, complete pairs,
complete usage; KG error rate <2%; no wrong-graph mutations; no
identical-argument repeats after deterministic errors; zero KG calls on
no-memory tasks; ≥95% correct graph routing on scoped host/general/
project calls; correctness no lower than no-KG; 100% committed writes on
valid deterministic inputs. If any criterion is unknown or fails, the
report says `LIVE_NOT_PROVEN` and names the failures. A mock or offline
run is always reported `NOT_RUN`, never as live evidence.

## Reading the report

- Denominators are explicit: a zero denominator rate is `null`, not 0.
- Categories are split into debugging, architecture, feature,
  host-general and no-memory; token/wall deltas are paired by
  case+repeat, and incomplete pairs are flagged, never hidden.
- The report distinguishes committed durable writes (graph fixture hash
  actually changed) from later observed reuse in a fresh phase-2
  session, wrong-graph calls, help/schema share, dump outliers
  (>10000-byte single responses), same-tool retry chains and
  identical-argument repeats.
- The connected MCP version/tool inventory is reported only when the
  adapter reports it; the source revision is never substituted for the
  connected binary's version.

## Layout

- `cases/` — 15 frozen synthetic cases (hashes in `cases/manifest.json`;
  regenerate deterministically with `generate_cases.py` only when
  intentionally changing fixtures, then re-freeze). Each seed contains
  equivalent ordinary evidence so the no-KG arm is solvable.
- `harness.py` — manifest validation, isolated paired runner (seeded
  ordering, per-run timeout, no-shell argv, redaction), objective
  grader, JSON/Markdown reports.
- `mock_adapter.py` — deterministic fake adapter for offline tests.
- `opencode_adapter.py` — concrete OpenCode adapter (above).
- `run.py` — CLI (`--mock` offline, `--dry-run`, `--live` explicit).
