# Tasks: Add low-friction typed MCP search and get

## 1. Implementation and verification (TDD)

- [ ] 1.1 Add stdio contract tests before implementation: tools/list exact names and schemas; default and explicit graph; missing graph; empty input; wrong types; quotes/semicolon injection; invalid limit/offset/match; missing ID and legitimate no matches; exact read-only graph byte preservation.
- [ ] 1.2 Define typed DTOs and shared graph resolution wiring; implement kg_find using SearchSession/typed execution, including deterministic paging, same-snapshot enrichment and no duplicated evaluation. Implement kg_get using shared normalized get boundary and same-snapshot details.
- [ ] 1.3 Assert ordered IDs/scores and explicit-match parity for fixture queries against CLI with equivalent settings; test repeated search/get and no implicit schema/help calls. Verify no legacy kg behavior/shape changes or new mutation paths.
- [ ] 1.4 Register both tools and coordinate exact six-tool enumeration after typed node add merges; update precise existing tool-enumeration tests and no-feedback tests. Ensure native errors, isError and text represent the same result; docs show minimal one-call examples and all flags.
- [ ] 1.5 Add failing SCL short find/search multiword/flag tests and implement literal joining before the first flag, with quoted and canonical multi-query compatibility. Run cargo test --locked --test mcp_read_tools, mcp_integration, application_contract, search_contract and agent_workflows; perform shared integration and full roadmap gate. Record evidence and archive only after gate.
