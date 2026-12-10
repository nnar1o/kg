# Audit: agent guidance and copyable examples

Date: 2026-12-10
Baseline: `a4a279c` (master, sprint 014 closed). Audit is against the runtime
that registers exactly six MCP tools: `kg`, `kg_find`, `kg_get`, `kg_help`,
`kg_node_add`, `kg_schema`.

## Obsolete or incomplete statements

| Location | Statement | Problem |
|---|---|---|
| `skills/kg/SKILL.md:214` | "Start with `kg_schema()` to discover valid types/relations." | Mandatory discovery before a simple read; contradicts typed one-call reads. |
| `skills/kg/SKILL.md` (no routing section) | Scoping is described only as a syntax choice. | No project/host/general domain routing; no conditional "skip only when no plausible memory". No retry bound, current-source verification or durable-write policy. |
| `docs/mcp.md:12-14` | Quick start: "Run `kg_schema` ... `kg_help` ... then `kg` to execute"; "Start with `kg_schema`..." | Routine schema/help is presented as a prerequisite instead of an optional tool for unfamiliar writes. |
| `docs/mcp.md:496-502` | Usage flow starts with `kg_schema()` and `kg_help(domain="node")`. | Same obsolete mandatory-discovery sequence. |
| `docs/mcp.md:84` | "No `budget_bytes` in sprint 014." | Correct for this branch, but must be reconciled by the bounded-read owner after that story integrates. Recorded here for task 1.4 coordination. |
| `src/bin/kg-mcp.rs:297` | `kg_workflow_prompt`: "First call `kg_schema` and `kg <graph> stats`, then ..." | The generated workflow prompt demands schema/stats before a simple read. |
| `src/bin/kg-mcp.rs:366` | Server instructions: "Use kg_schema to discover the graph schema and kg_help for command syntax." | Presented as routine guidance; lacks domain routing, retry bound, verification and write policy. |
| `src/init.rs:48-57` | `kg init --target mcp` recommends scripts and lists six tools but gives no domain-routing/retry/verification/write guidance. | Generated guidance does not produce project-aware behavior. |
| `docs/getting-started.md:121-141` | MCP setup stops at config; no first-call guidance. | A new user has no graph-selection or no-match guidance. |
| `docs/troubleshooting.md:216-232` | "MCP server starts but client does not show tools" checks only path/terminal. | Missing actual executable path, running version from initialize, `tools/list`, and client restart after upgrade. |
| `README.md:281-291` | Minimal project prompt: "update the graph as part of your work" without conditions. | Can be read as automatic acquisition/indexing; no domain routing, verification or explicit durable-write rule. |
| `README.md:57-102` | Connection section has no first-call or graph-domain guidance. | Quickstart does not point at the published template. |
| `docs/ai-prompt-graph-from-docs.md:71` | "If any command fails, include error and your fix." | No one-correction bound or typed recovery use; can encourage retries. |
| `docs/build-graph-from-docs.md` | Ingestion workflow only. | No stale-guidance statements, but no pointer to the shared template for ongoing agent behavior. |

## Valid material to preserve

- Canonical CLI grammar (`kg graph <name> node find ...`, `kg <graph> ...`) is
  current and supported; do not delete it while removing old MCP tool examples.
- The `kg_command` migration section in `docs/mcp.md` is explicitly historical
  and correctly marks the tool as removed. Keep it as migration documentation.
- Legacy storage notes, `--legacy` behavior and the feedback/adaptive removal
  note are current compatibility statements, not obsolete tool examples.
- Explicit ingestion prompts remain valid: they are deliberate acquisition
  workflows, not automatic indexing.

## Verify after edits

- No active instruction says schema/help/list/stats is mandatory before a
  simple read.
- Every copyable MCP call uses a registered tool and a valid argument shape.
- No active instruction claims adaptive feedback, automatic indexing or
  automatic graph routing.
- Setup troubleshooting covers executable path, actual server version,
  `tools/list` and restart after upgrade.
