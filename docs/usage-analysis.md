# Local KG usage analysis (read-only, opt-in)

`sprint-017-story-local-usage-analysis`: a standalone Python 3
standard-library analyzer for a **user-supplied derived** usage database
(`kg_usage.db`). It is not production telemetry: no runtime collection,
no network/provider calls, no scheduling, and it never modifies its input.

## Real-schema status: NOT_VERIFIED / NOT_RUN

The actual derived view definitions, the external `build_db.py` / `q.py`
scripts, and a real database were **not supplied** for this change and are
not in this repository. Therefore:

- the real view/column names, timestamp units and historical
  classifications are **NOT_VERIFIED** — never invent columns from memory;
- validation against a real database is **NOT_RUN** until the operator
  supplies one locally (see workflow below) — no historical total (such as
  any previously reported call count) is claimed reproduced;
- everything verified here runs against a **frozen synthetic fixture**
  only (`tools/usage-analysis/tests/test_report.py`).

The existing external `build_db.py` remains authoritative for building the
derived DB and `q.py` for ad-hoc queries; this tool does not duplicate or
replace them and does not assume their CLI flags.

## Frozen synthetic fixture (independent expected counts)

Window `[2026-01-01, 2026-04-01)` UTC, derived views
`v_kg`, `v_session_kg`, `v_errors`, `v_kg_first` over synthetic tables with
deliberately different actual column names (see
`tools/usage-analysis/example-mapping.json`):

| Metric | Expected |
|---|---|
| Valid calls | 16 (Jan 9, **Feb 0**, Mar 7); duplicate call id excluded ×1, out-of-window ×2 |
| Outcome | ok 12, error 3 (`NOT_FOUND` ×2, `GRAPH_REQUIRED` ×1), unknown 1; ok rate 0.75 |
| Operations | read 11, write 3, meta 2 |
| Output (chars) | 15/16 observed, sum 1723, p50 50, p95/max 600; top session 1416/1723; meta 1000/1723 |
| Nonempty reads | 6/7 successful reads with observable result presence |
| Retries | 3 events (2 same-arg, 1 changed-arg), denominator 3, max chain 3 calls |
| KG-first | eligible top-level 2 (early 2, late 0), no-KG 1; subordinate session excluded |
| Reuse | 1/3 unique committed (graph,node) pairs (1 same-session + 1 graph-mismatch read excluded) |
| Cross-checks | `v_errors` = error calls, `v_kg_first` = sessions with KG — both match |

Exact assertions live in `FrozenFixtureTest.test_exact_counts`.

## Operator workflow (monthly, local only)

1. Rebuild the derived DB yourself with your existing external builder,
   e.g. (your own script/flags — not bundled here):

   ```sh
   python3 /path/to/your/build_db.py   # produces kg_usage.db locally
   ```

2. Inspect the actual schema read-only and write your own mapping from
   what you observe (do not copy column names blindly):

   ```sh
   sqlite3 "file:/absolute/path/kg_usage.db?mode=ro" \
     ".schema v_kg" "PRAGMA table_info(v_kg);"
   sqlite3 "file:/absolute/path/kg_usage.db?mode=ro" \
     ".schema v_session_kg" ".schema v_errors" ".schema v_kg_first"
   ```

   Mapping is versioned JSON: explicit source view (one of the four known
   names; event-level `v_kg` required), normalized field → actual column,
   timestamp encoding (`iso_utc` | `unix_seconds` | `unix_millis`), and
   value mappings for outcome/operation. Bucket labels are allowlisted to
   `project|host|general|other|unknown` (plus optional `bucket_allowlist`
   for a declared historical heuristic); anything else becomes `other`.
   No SQL expressions are accepted.
   Start from `tools/usage-analysis/example-mapping.json` and adapt names
   to your observed schema; required `v_kg` fields are `call_id`,
   `session_id`, `timestamp`, `tool`, `outcome` (`sequence` optional,
   ordering then falls back to timestamp + call id). Unknown views/fields
   and missing required columns **fail closed** with an actionable error;
   absent optional evidence marks the metric `unavailable`, never zero.

3. Run the report (output directory must be local and git-ignored; it
   refuses paths colliding with the input DB):

   ```sh
   python3 -I tools/usage-analysis/report.py \
     --db /absolute/path/kg_usage.db \
     --mapping /absolute/path/usage-map.json \
     --from 2026-01-01 --to 2026-02-01 \
     --out /absolute/local/output
   ```

   Bounds are UTC half-open `[from, to)`; every calendar month in the
   window is reported, including zero-call months. Outputs are
   deterministic `usage-summary.json` + `usage-report.md` for an unchanged
   snapshot/mapping/window. The input is opened SQLite read-only
   (`mode=ro`, `PRAGMA query_only=ON`); verify with your own hash before/
   after if desired — the test suite asserts the hash is unchanged.

4. Interpret descriptively only: ok/error/unknown counts with explicit
   denominators, retry chains, KG-first coverage, observed cross-session
   reuse of committed ids, and output sizes **in the unit the source
   actually measured** (chars vs UTF-8 bytes vs tokens are never converted
   into each other). Nonempty output/reads and reuse are proxies, not
   semantic relevance, time savings, or causal effectiveness. Reports
   contain aggregates only — no session names, paths, raw args/arg hashes,
   node ids, or message content; session outliers use opaque report-scoped
   ids. Alert thresholds (error ≥2%, any known `graph_required`, meta
   output >10%, same-argument chains ≥3, top-session share >25%) are
   proposed human-review diagnostics, not gates or observed guarantees.

No cron/automation is installed; rerun steps 1–3 monthly by hand.

## Tests

```sh
python3 -m unittest discover -s tools/usage-analysis/tests -p 'test_*.py'
```

Synthetic fixtures only; no network, no private DB. Coverage includes
schema mismatch, privacy, read-only input hash, unknowns, UTC boundaries
(ISO and unix encodings), duplicates, retries (same/changed/unknown args,
equal timestamps, cross-session isolation), output outliers/units,
cross-session reuse (graph mismatch, same-session, ambiguous order),
subagent/no-KG coverage, and deterministic output.
