# Explicit search corpus (tasks 11.7 / 11.8)

Frozen machine-readable oracle for the explicit lexical search contract
(`--match ranked|any|all|phrase|exact-id`). Derived from every oracle row of
`openspec/changes/archive/2026-12-09-complete-typed-api/search-contract.md`
(section 6, FNV-1a `2d65a240575ce413` recorded in `cases.json`) plus the extra
cases listed there: invalid malformed exact-id, `--exclude` phrase vs split
fields, repeated PHRASE term, Unicode NFC, metadata-hidden exact ID, zero
hits, `offset >= total`, and equal-score tie paging.

## Files

- `gen.py` — deterministic generator. Run: `python3 gen.py` (rewrites
  `graph-*.json` and `cases.json`). Edit the generator, never the outputs.
- `graph-{http,db,auth,tech,unicode,phrase,note,exact,meta}.json` — 9 graphs.
- `cases.json` — 39 cases. Schema per case:
  `{id, graph, query, options{match,limit,offset,exclude?,filters?,sort?,explain?,include_features?,include_metadata?}, expected_ids, expected_total, expected_returned, expected_order?, categories[], expected_score?, expected_origin?, expected_groups?, expected_warning_codes?, expected_error_contains?}`.
  `expected_ids` is the full eligible set after exclusions/filters, before
  paging; `expected_total` = page total; `expected_returned` = hits on the
  configured page; `expected_order` only where order is algorithm-independent.

Coverage: any×11, all×14, phrase×8, exact-id×6; negatives×12 (zero-hit,
exclude, neighbor-only, metadata-hidden, unknown id, malformed id).

## Runner (11.8)

`tests/search_corpus.rs` (in the normal `cargo test` suite):

- `corpus_all_cases_match_oracle` — session oracle vs expected sets/counts.
- `corpus_invariant_across_algorithms` — any/all cases identical under
  bm25 / fuzzy / hybrid (`SearchSession::from_graph`).
- `cli_mcp_parity_representative` — 25 representative cases: CLI
  `kg graph <g> node find ... --match ... --json` and stdio MCP
  `node find ... --json` (graph arg) return identical totals/counts/id order
  as the session.
- `explain_full_parity_session_cli_mcp` — `--explain full` summary bytes equal
  across session/CLI/MCP; `explain_hit` evidence non-empty per page hit.
- `evidence_budget_mcp_compact_lt_full_ranked` — MCP wire compact < full on
  the ranked path (explicit-search JSON is identical ± `--full` by design).

Reproduce: `cargo test --locked --test search_corpus`

## Recorded actuals (2026-12-09)

All 39 cases pass; all invariance and parity checks pass (5/5 tests).
Actuals equal expectations for every case (sets, totals, returned counts,
order, score 1000/exact_id origin for `exact_concept_alpha`, 1 group for
`auth_synonym_all_one_group`, `invalid_validity` warning for
`valid_at_inclusive_and_warning`, malformed-id error for
`exact_malformed_error`).

Explain-full bytes (`unicode_explain_full`, query `żółć`, mode all):
`concept:a` summary 577 B (score 1000, lexical), `concept:c` summary 308 B
(score 0, rule_only). Session == CLI == MCP byte counts.

One oracle correction during bring-up: `snake_matches_words_only` —
query `snake` (all) matches the two-word node name `snake case` but not the
compound atoms `snake_case`/`snake-case`, per the atomic-atom rule.
