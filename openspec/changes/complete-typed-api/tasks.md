## 1. Contract
- [ ] 9.1 Inventory every current command with result variant, scope, mutation and rendering; add serialization fixtures for typed Review, KQL, vector and transfer results. Define status/isError/warnings table and schema_version; tests fail on missing commit/warning.
## 2. Typed read results (parallel with transfer handlers)
- [ ] 9.2 Move quality review/report, KQL, vector find, baseline and existing machine-readable list/facts/annotate/quality results to typed domain results. Reuse current structs; preserve text and CLI JSON compatibility. Remove any JSON-as-text path for machine-readable routes.
- [ ] 9.3 Extend application_contract tests for actual CLI/MCP field parity, exact ordering and errors; convert review acceptance to typed findings. Test vector fractional score without integer coercion.
## 3. Mutations and warnings
- [ ] 9.4 Route create/merge/import-csv/import-md/import-json/vector import through typed mutation result; expose counts, target, status and warnings from sprint 7. Remove post-commit fallible reread used only for formatting; test primary state after each fault seam.
- [ ] 9.5 Implement not_committed/committed/durability_uncertain on MCP step and error mapping; strict stops on definite failure or uncertainty; best_effort may continue after definite failure but SHALL stop on uncertainty to avoid compounding unknown durability. Test first committed step preserved and third not attempted after uncertainty.
- [ ] 9.6 Replace global request event-log mode with immutable per-command context; add barrier-based concurrent Rust API test with one request opting in, another not. No env mutation. Verify event warning transport.
## 4. Gate
- [ ] 9.7 Document result schema and examples in docs/mcp.md, CLI and skill; run application_contract, mcp_integration, agent_workflows, persistence_hardening plus common gate. Review remaining ResultData::Text uses against inventory, validate and record evidence.
