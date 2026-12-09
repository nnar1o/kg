## 1. Fixed corpora (parallel)
- [ ] 11.1 Author architecture corpus and >=20 positive/5 negative queries with oracle rationale, required node/relation/note/alias minimums.
- [ ] 11.2 Author debugging corpus with same minimums and symptom/fact/neighbor/distractor queries.
- [ ] 11.3 Author decisions corpus with same minimums and temporal review/KQL cases. Verify total category coverage and >=10 multi-relevant cases.
## 2. Evaluation
- [ ] 11.4 Extend retrieval_eval with recall/precision tests, fixture schema/coverage validator and per-mode/category report; fail on missing, duplicate or invalid expectations. Freeze fixture hash and record pre-tuning baseline.
- [ ] 11.5 Evaluate actual CLI/MCP output size and evidence coverage, compare compact/full/export, include duplicated wire fields; record bytes, no unsupported token claims.
- [ ] 11.6 Add deterministic offline gate for thresholds and existing fixtures. If thresholds fail, add targeted deterministic fixes with failing tests first; preserve oracle and no removed features. Document per-case failure and remaining issue rather than changing expected data.
## 3. Search contract corpus
- [ ] 11.7 Freeze >=24 explicit-search oracle cases as specified in design.md, separate from ranked corpus; test eligibility, phrase/number/synonym/exclusion semantics, metadata filters before limit, ties/multi-query, explain-on/off and actual CLI/MCP parity across Fuzzy/BM25/Hybrid. Record per-case coverage and explanation bytes, fail on incorrect eligibility or exclusions.
## 4. Gate
- [ ] 11.8 Run retrieval_quality, release_gate, agent_workflows and common gate; commit corpus, reproducible commands, per-query results, aggregate metrics, context-size evidence and review of changes. Validate OpenSpec.
