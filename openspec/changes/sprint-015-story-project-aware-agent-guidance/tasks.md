# Tasks: Make KG-first conditional, concise and actionable

## 1. Implementation and verification (TDD)

- [x] 1.1 Audit README, docs/mcp.md, docs/getting-started.md, docs/troubleshooting.md, skill, generated kg init --target mcp guidance, both server prompts, help and ingestion examples for graph selection, tool names and mandatory discovery; list obsolete statements.
- [x] 1.2 Create compact English docs/agents-kg-template.md and update skill, quickstart and server instructions with domain-routed KG-first for project/host/general, retry bound, current-source/config verification and explicit durable write policy, exact retry policy, global/project and delegated review/subagent templates; include correct default and explicit graph examples.
- [x] 1.3 Add fixture-backed scripted workflow acceptance for project/host/general routing, successful no-match fallback, missing graph repair from valid hints, no-memory no-call case, actionable one-correction failure recovery, delegated review and generated prompt validation and cross-session typed create/read or note reuse; distinguish scripted contract from live agent behavior.
- [x] 1.4 Coordinate docs after both budget stories' integration, verify examples with real tools, check actual MCP executable/version/tools/list troubleshooting, remove obsolete tool examples without removing valid canonical CLI grammar, and check no claims of adaptive feedback or automatic indexing. Run agent_workflows and mcp_integration plus shared roadmap gate; record evidence.
