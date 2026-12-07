## 1. Review rules (parallel rule groups)

- [x] 1.1 Add typed finding/report structures and stable code/severity sort/dedup/limit. Add pure tests with fixture graph and explicit as_of.
- [x] 1.2 Implement structural and temporal findings using existing validator and time parser; test dangling references, malformed ranges, expired versus current records. Do not invent semantic contradictions.
- [x] 1.3 Adapt existing missing description/facts/source, duplicate and edge-gap reports; attach evidence and question templates. Respect type rules, exclude internal metadata, deterministic dedup/order. No file traversal or mutations.

## 2. Interface and workflow (after 1.1)

- [x] 2.1 Add quality review to cli.rs, app/graph_query_quality.rs and typed execution; render compact text/JSON. Canonical MCP script route and help support it. Validate as_of and limit, return total before limiting.
- [ ] 2.2 Test one fixture per code, clean graph, stable ordering, limit, repeated queries and graph bytes unchanged. Test CLI/MCP parity and review -> explicit edit -> review; verify unrelated findings remain.
- [ ] 2.3 Document examples and limitations in docs, MCP help and skill. No automatic fixer or LLM integration. Run cargo test --test graph_quality, --test mcp_integration and common gate; OpenSpec validation and Unreleased note.
