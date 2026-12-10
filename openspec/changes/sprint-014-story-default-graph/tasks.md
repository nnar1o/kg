# Tasks: Resolve a configured MCP default graph

## 1. Implementation and verification (TDD)

- [x] 1.1 Capture unmodified master baseline and add failing resolver unit tests: flag > env > config, env without config, nearest ancestor, HOME host vs nested project default and config shadowing, no default, blank/invalid value, unreadable/malformed config when consulted. Test via injected inputs/temp dirs; do not mutate process-global environment in parallel unit tests.
- [x] 1.2 Add real stdio tests in tests/mcp_default_graph.rs for omitted graph with configured default (SCL and canonical fragment), precedence A/B/C, use scope, explicit per-line override, next request reset, two independent instances, graphless global list/create, unconfigured graph_required and missing default graph not_found. Hash both fixture graphs before/after reads; assert correct target and unchanged non-target after writes.
- [x] 1.3 Implement startup flag/config resolution and shared immutable scope resolution. Preserve old run_script caller behavior; test invalid selection and strict/best_effort recovery.
- [x] 1.4 Run existing tests/mcp_integration.rs, tests/application_contract.rs, tests/agent_workflows.rs, tests/persistence_hardening.rs; audit no regressions in commit/durability handling.
- [x] 1.5 Update default-graph sections of docs/mcp.md, README and skills/kg/SKILL.md; record user-facing compatibility in Unreleased changelog. Give exact HOME/project .kg.toml and explicit general override examples, startup-cwd limitation, env precedence and no-default behavior.
- [x] 1.6 Complete shared roadmap gate; record exact commands, results, candidate commit and validation; archive only after sprint gate. Gate passed — evidence in verification.md. Archive/sync deferred to sprint gate (graph-discovery + typed-read-tools incomplete).
