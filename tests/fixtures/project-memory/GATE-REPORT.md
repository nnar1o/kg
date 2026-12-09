# Full gate report (task 11.9) — 2026-12-09

## Gate suites (all pass, deterministic, offline)

```
cargo test --locked --test retrieval_quality --test release_gate \
  --test agent_workflows --test project_memory_gate \
  --test search_corpus --test context_size
cargo test --locked   # full suite also green (294 lib tests + all integration)
```

| suite | tests | result |
|---|---|---|
| retrieval_quality | 10 | pass |
| release_gate | 5 | pass |
| agent_workflows | 11 | pass |
| project_memory_gate (11.6) | 3 | pass |
| search_corpus (11.7/11.8) | 5 | pass |
| context_size (11.5) | 3 | pass |

## Aggregate metrics (k=5, current; frozen baseline in `manifest.json`)

| corpus | mode | hit@5 | MRR | nDCG@5 | P@5 | R@5 | FP |
|---|---|---|---|---|---|---|---|
| architecture | fuzzy | 0.955 | 0.8121 | 0.8453 | 0.2455 | 0.7500 | 0 |
| architecture | bm25 | 0.909 | 0.8561 | 0.8621 | 0.2273 | 0.7071 | 0 |
| architecture | hybrid | 0.955 | 0.8523 | 0.8677 | 0.2364 | 0.7381 | 0 |
| debugging | fuzzy | 1.000 | 0.9432 | 0.9573 | 0.2545 | 0.7857 | 0 |
| debugging | bm25 | 1.000 | 1.0000 | 1.0000 | 0.2545 | 0.7857 | 0 |
| debugging | hybrid | 1.000 | 0.9773 | 0.9832 | 0.2545 | 0.7857 | 0 |
| decisions | fuzzy | 0.960 | 0.9200 | 0.9273 | 0.2320 | 0.8000 | 1 |
| decisions | bm25 | 1.000 | 0.9800 | 0.9820 | 0.2400 | 0.8333 | 0 |
| decisions | hybrid | 0.960 | 0.9000 | 0.8781 | 0.2160 | 0.7667 | 1 |

Hard gates hold: hit@5 ≥ 0.80 and MRR ≥ 0.65 for every corpus×mode; no
metric degraded > 0.02 vs the frozen pre-tuning baseline (debugging/hybrid
MRR improved 0.9545 → 0.9773 after the 11.6 exact-ID fix); false positives
≤ baseline everywhere (decisions keeps its 1 documented FP in fuzzy/hybrid);
exact-ID/exact-name top-1 enforced by `exact_id_cases_hit_top1`.

## Evidence files

- `gate-results.json` — per-query results (252 ranked finds: hit@5, first
  expected rank, reciprocal rank, top-5 ids) + aggregates above.
  Regenerate: `python3 tests/fixtures/project-memory/gate_report.py`
  (needs `cargo build --locked`; optional binary path arg).
- `manifest.json` — frozen fixture hashes (FNV-1a) + pre-tuning baseline.
- `context-size.json` — actual UTF-8 CLI/MCP byte measurements (11.5);
  regenerate with `measure_context.py`.
- `../search-contract/` — 39-case explicit-search corpus + runner results
  (11.7/11.8, see its README).

## Review of changes in this change

1. Corpora (11.1–11.3): architecture/debugging/decisions project-memory
   graphs with golden sets (≥20 positive + 5 negative queries each,
   category minimums, multi-relevant cases).
2. Metrics (11.4): `precision_at_k`/`recall_at_k` + `expected_count` and
   `validate_against_graph` in `src/retrieval_eval.rs`; validator wired into
   `eval_golden_set`; `k` pin removed from golden fixtures.
3. Context size (11.5): byte measurement script + `tests/context_size.rs`.
4. Gate + fix (11.6): `tests/project_memory_gate.rs`; narrow exact-ID
   separation in `src/output.rs` (`boost_exact_id_candidate`) fixing the
   `debugging/exact_id_dlq` top-1 failure without editing the oracle.
5. Search corpus (11.7/11.8): 39 frozen cases over 9 graphs +
   `tests/search_corpus.rs` (session oracle, cross-algorithm invariance,
   CLI/MCP parity, explain parity, evidence budget).
6. This report (11.9): `gate_report.py` + `gate-results.json` + this file.

No features removed; no oracle edited to pass (the two bring-up corrections
were to the newly generated search-corpus expectations in `gen.py`, with
reasons recorded in `../search-contract/README.md`).
