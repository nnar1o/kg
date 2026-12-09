## 1. Contract
- [ ] 9.1 Inventory every current command with result variant, scope, mutation and rendering; add serialization fixtures for typed Review, KQL, vector and transfer results. Define status/isError/warnings table and schema_version; tests fail on missing commit/warning.
## 2. Typed read results (parallel with transfer handlers)
- [ ] 9.2 Move quality review/report, KQL, vector find, baseline and existing machine-readable list/facts/annotate/quality results to typed domain results. Reuse current structs; preserve text and CLI JSON compatibility. Remove any JSON-as-text path for machine-readable routes.
- [ ] 9.3 Extend application_contract tests for actual CLI/MCP field parity, exact ordering and errors; convert review acceptance to typed findings. Test vector fractional score without integer coercion.
## 3. Mutations and warnings
- [ ] 9.4 Route create/merge/import-csv/import-md/import-json/vector import through typed mutation result; expose counts, target, status and warnings from sprint 7. Remove post-commit fallible reread used only for formatting; test primary state after each fault seam.
- [ ] 9.5 Implement not_committed/committed/durability_uncertain on MCP step and error mapping; strict stops on definite failure or uncertainty; best_effort may continue after definite failure but SHALL stop on uncertainty to avoid compounding unknown durability. Test first committed step preserved and third not attempted after uncertainty.
- [ ] 9.6 Replace global request event-log mode with immutable per-command context; add barrier-based concurrent Rust API test with one request opting in, another not. No env mutation. Verify event warning transport.

## 4. Shared search contract (9B; dependency order in design.md)
- [ ] 9.7 Freeze ranked CLI/MCP baseline, public types and JSON/oracle in search-contract.md; implement snapshot-aware session entry point, legacy projection and validation tests. One owner commits interfaces before leaves.
- [ ] 9.8 Implement strict technical atom tokenizer, canonical term groups and ANY/ALL/PHRASE/EXACT-ID/exclusions in search/terms.rs. Test numbers, C++/C#/HTTP/2/versions/snake_case, NFC, repeated terms, synonyms, split fields, neighbor-only and malformed input.
- [ ] 9.9 Implement metadata/validity filters and typed sort/page helpers in search/filters.rs. Test missing values, self-loop count, ties, offset/limit overflow; no scorer edits.
- [ ] 9.10 Integrate eligibility and pipeline in output.rs/search/session.rs: raw score once, rule origins, normalize before filters, counts/paging/Browse and legacy wrappers. Test score invariance, rule-only zero, exact-ID, ranked parity and snapshot binding.
- [ ] 9.11 Capture bounded actual mode trace with scorer owner; implement summary/coverage and selected-hit evidence in search/explain.rs, config/field weights, spans, origin, Full budget. Test no reranking, parity and stale-page error.
- [ ] 9.12 Implement CLI/SCL option mapping, --offset, validation/help using shared types. Preserve quoting, multiple queries and vector compatibility. Own cli.rs/scl.rs until integration.
- [ ] 9.13 Integrate native typed search results, original JSON/text/MCP fields plus opt-in fields and actual adaptive rendered count. Test Full budget, default shape and rule origin; integration owner edits app/contract.rs/app/render.rs/app/graph_node_edge.rs/lib.rs.
- [ ] 9.14 Run oracle for all lexical modes and actual CLI/stdio MCP/Rust API parity, same snapshot/options, errors and no primary writes. Update help/docs/mcp.md/SCL docs/skill.
## 5. Gate
- [ ] 9.15 Run application_contract, mcp_integration, agent_workflows, persistence_hardening, retrieval_quality, new search tests and common gate. Review remaining ResultData::Text uses and all adapters; validate and record evidence.
