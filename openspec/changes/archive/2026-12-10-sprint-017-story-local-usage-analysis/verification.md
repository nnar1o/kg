# Verification — sprint-017-story-local-usage-analysis

Date: 2026-12-10. Worktree branch: `sprint-017-story-local-usage-analysis`
(baseline master c947654). Real derived DB: none supplied in the repo and
no local DB was explicitly authorized for this run, so real-input
validation is **NOT_RUN** and the real schema remains **NOT_VERIFIED**
(see `docs/usage-analysis.md`). No real data, logs, or telemetry committed.
No Rust runtime code changed.

## Spec scenario verification (synthetic fixture only)

| Scenario | Evidence | Result |
|---|---|---|
| Monthly report | `FrozenFixtureTest.test_exact_counts`: Jan 9 / Feb 0 / Mar 7 calls, UTC half-open `[2026-01-01,2026-04-01)`, deterministic JSON+Markdown (byte-identical rerun) | PASS |
| Missing schema or metric | `test_missing_mapped_column_fails_closed`, `test_missing_required_field_fails_closed`, `test_unknown_view_name_fails_closed` (exit 2, no output files); `test_optional_metrics_unavailable_not_fabricated`, `test_no_kg_unavailable_without_session_coverage` (metrics `unavailable`, listed in `missing_fields`) | PASS |
| Cross-session reuse | Frozen 1/3 unique committed pairs (same-session and graph-mismatch reads excluded); `test_ambiguous_reuse_equal_ts_no_sequence_excluded` | PASS |
| Offline verification | `test_privacy_and_readonly_and_determinism` (input SHA-256 unchanged, no secret session/node/graph/arg/path strings in outputs); all tests synthetic, stdlib only | PASS (real-input NOT_RUN) |

Additional covered cases: unix_seconds/unix_millis encodings, invalid
timestamps counted, equal-timestamp retry order via sequence, cross-session
retry isolation, unknown-arg retries, mixed chars/bytes units never
converted, secret-bucket redaction + allowlisted heuristic bucket,
empty-window zero month, output/input collision rejected, cross-check
mismatch reported.

## Commands and actual outcomes

| Command | Outcome |
|---|---|
| `python3 -m unittest discover -s tools/usage-analysis/tests -p 'test_*.py'` (Python 3.9.6) | 16 tests, OK |
| `openspec validate sprint-017-story-local-usage-analysis --strict` | valid (after shortening the >500-char requirement text in the delta spec; scenarios unchanged in meaning) |
| `openspec validate --all --strict` | 8 passed, 1 failed — sole failure is the parallel sibling change `sprint-017-story-agent-effectiveness-benchmark` (same pre-existing long-requirement warning), out of scope for this change |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --locked --all-targets -- -D warnings` | clean |
| `cargo test --locked` | 749 passed, 0 failed, 1 ignored |
| `cargo bench --locked --no-run` | built all bench executables |

## Limitations

- Real `v_kg`/`v_session_kg`/`v_errors`/`v_kg_first` column names, timestamp
  units and historical classifications: **NOT_VERIFIED**. The operator must
  inspect their actual DB and adapt the mapping (workflow in
  `docs/usage-analysis.md`); the tool fails closed on mismatch.
- KG-first no-KG coverage and reuse require the optional session/graph/id
  evidence described in the design; otherwise they report `unavailable`.
- CI on the merged master commit was not run (local gate only); archival/
  sync and any commit are left to the integrating owner.
