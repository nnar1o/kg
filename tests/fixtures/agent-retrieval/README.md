# agent-retrieval frozen corpus (sprint-016)

Independent synthetic oracle for the deterministic Agent search profile,
frozen BEFORE any Agent tuning (task 1.1). Never edit graphs/cases to
improve metrics; regenerate only with `python3 gen.py` (deterministic).

- `graph.json` — 43 core nodes (payments/tickets, split description/facts/
  notes, neighbor-only hubs, Features, Unicode, technical atoms, synonyms).
- `graph-noisy.json` — core + 2000 deterministic distractors (safe lorem
  pool; never a full positive combination or discriminating atom).
- `cases.json` — 33 positives (`expected` sets + `exact_top1` flags) and
  18 negatives that must return zero Agent hits. `k=5`.
- `manifest.json` — FNV-1a hashes of the three files above, counts.
- `baseline-ranked.json` — pre-tuning ranked metrics (include_features=true,
  limit 5, noisy graph) computed with the old ranked path: hit@5, exact
  top1, micro precision, P@5, multi recall, MRR/nDCG, negative hits, page
  bytes, and the full returned-id lists for exact parity checks.

Gates (tests/agent_retrieval.rs, Agent mode): hit@5 >= 0.90, exact top1
= 1.0, zero negative hits, no duplicates, micro precision >= 0.80,
multi recall@5 >= 0.80.
