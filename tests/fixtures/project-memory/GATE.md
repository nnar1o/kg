# Project-memory gate (11.6)

Deterministic offline gate: `cargo test --locked --test project_memory_gate`
(also covered by `retrieval_quality` / `release_gate` in the full suite).

Enforces per corpus×mode (fuzzy/bm25/hybrid, k=5): hit@5 ≥ 0.80, MRR ≥ 0.65,
aggregate MRR/nDCG@5 degradation ≤ 0.02 vs the frozen baseline in
`manifest.json`, no-match false positives ≤ baseline, exact-ID/exact-name
top-1, category + corpus minimums, and manifest FNV-1a hashes of the frozen
oracle fixtures. The oracle is never edited to pass; improvements over the
frozen baseline are allowed and recorded here.

## Per-case failure found and fixed

- Case `debugging/exact_id_dlq` (`datastore:dead_letter_queue`): hybrid ranked
  find placed `process:dlq_replay` first (1027) above the exact node (1026) —
  normalized 987 + authority 40 vs normalized 1000 + authority 26. Fuzzy alone
  ranked the exact node first.
- Fix (narrow, deterministic): `boost_exact_id_candidate` in `src/output.rs`
  lifts a unique exact stored/normalized ID match's raw score above the corpus
  max before ln-normalization in `compose_scores`, preserving
  `score = normalized_relevance + authority_applied`. Ambiguous matches get
  no boost. Regression tests: unit
  `exact_id_query_ranks_exact_node_first_despite_authority_gap` +
  `exact_id_cases_hit_top1` gate test.
- Effect: debugging/hybrid MRR improved 0.9545 → 0.9773 vs frozen baseline;
  no corpus/mode regressed beyond tolerance, false positives unchanged.

Reproduce:
`cargo test --locked --test project_memory_gate exact_id_cases_hit_top1`
