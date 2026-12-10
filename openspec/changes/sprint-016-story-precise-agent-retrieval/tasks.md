# Tasks: Introduce a deterministic high-precision agent search profile

## 1. Implementation and verification (TDD)

- [x] 1.1 Freeze new independent synthetic oracle and deterministic generator under tests/fixtures/agent-retrieval/; commit fixture hashes and pre-tuning baseline using old ranked path. Add failing tests for exact identity, technical/numeric discriminators, Feature visibility, direct ALL including notes, neighbor-only and unrelated no matches, multiple equal names, ambiguity, no groups, stable scores/paging.
- [x] 1.2 Implement shared Agent match mode with existing term preparation, ID normalization and direct_eligible, same snapshot and single score evaluation. Apply tier comparator and truthful origin/reason; keep explicit modes/default ranked unchanged; handle exhaustive match consumers without changing unrelated UI behavior.
- [x] 1.3 Make kg_find default match=agent and include Features when not explicitly disabled in agent mode; verify explicit ranked retains previous behavior. Extend typed read contract and budget tests with match_reason/feature visibility.
- [x] 1.4 Run new offline corpus and existing search_contract/search_corpus/retrieval_quality/project_memory_gate tests plus ranked parity. Report positive hit@5, exact top1, negative false positives, micro returned precision, P@5, multi recall, MRR/nDCG, size and performance with frozen expectations. Gate hard targets; measure same-host ranked latency and agent profile separately.
- [x] 1.5 Update docs/skill/examples and Unreleased changelog. Run full roadmap gate, record evidence, do not archive if quality/compatibility gates fail.
