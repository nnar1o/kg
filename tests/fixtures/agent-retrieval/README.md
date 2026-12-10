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

## Verification evidence (task 1.4, same host, release build)

Agent profile on `graph-noisy.json` (33 positives, 18 negatives, k=5):
hit@5=1.0000, exact_top1=9/9 (1.0), micro returned precision=1.0000,
P@5=0.2485, multi recall@5=1.0000, MRR=1.0000, nDCG=1.0000,
found=41 returned=41, negative hits=0, duplicates=0.
Ranked parity vs frozen `baseline-ranked.json`: exact (metrics + returned
ids). Named suites green: agent_retrieval (15), search_contract,
search_corpus, retrieval_quality, project_memory_gate.

Warm latency on the noisy graph (2044 nodes, 51 corpus queries x 20,
median): ranked 2.05ms, all 16.41ms, agent 18.37ms; mean page bytes
ranked 705, agent 440. Agent is a direct scan at the pre-existing `all`
mode cost (reported separately per design); the ranked evaluation path
is unchanged, so no ranked latency regression applies.
