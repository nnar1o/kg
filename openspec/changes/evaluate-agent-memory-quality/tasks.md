## 1. Fixed corpora (parallel)
- [x] 11.1 Author architecture corpus and >=20 positive/5 negative queries with oracle rationale, required node/relation/note/alias minimums.
- [x] 11.2 Author debugging corpus with same minimums and symptom/fact/neighbor/distractor queries.
- [x] 11.3 Author decisions corpus with same minimums and temporal review/KQL cases. Verify total category coverage and >=10 multi-relevant cases.
## 2. Evaluation
- [x] 11.4 Extend retrieval_eval with recall/precision tests, fixture schema/coverage validator and per-mode/category report; fail on missing, duplicate or invalid expectations. Freeze fixture hash and record pre-tuning baseline.
- [x] 11.5 Evaluate actual CLI/MCP output size and evidence coverage, compare compact/full/export, include duplicated wire fields; record bytes, no unsupported token claims.
- [ ] 11.6 Add deterministic offline gate for thresholds and existing fixtures. If thresholds fail, add targeted deterministic fixes with failing tests first; preserve oracle and no removed features. Document per-case failure and remaining issue rather than changing expected data.
## 3. Search contract corpus
- [ ] 11.7 Freeze >=32 machine-readable explicit-search cases including all search-contract.md oracle rows, technical/Unicode tokens, numeric/phrase/synonym/exclusions, missing metadata/validity and independent groups. Validate fixture schema and expected sets independently of scoring.
- [ ] 11.8 Run oracle for all lexical algorithms and CLI/stdio MCP parity, score invariance under filters/sort/paging, deterministic order/ties, rule origins, evidence budget and explain-on/off. Record per-case expected/actual sets, counts and explanation bytes; fail on incorrect eligibility/exclusion.
## 4. Gate
- [ ] 11.9 Run retrieval_quality, release_gate, agent_workflows and common gate; commit corpus, reproducible commands, per-query results, aggregate metrics, context-size evidence and review of changes. Validate OpenSpec.
