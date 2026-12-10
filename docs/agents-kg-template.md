# Portable agent guidance for kg-mcp

Copy the operational block into your **global** agent instructions and the
project override into the repository's instruction file. The names `project`,
`host` and `general` are examples of user configuration, not built-in defaults.

## Operational block (copy)

For a task with plausible prior knowledge, query the graph for its domain:
**project** for project work, **host** for machine setup and troubleshooting,
**general** for reusable knowledge not tied to a project or host. Names are
configuration, not defaults. Use an explicit graph to override the
default only when needed; never cross graphs. Skip KG only when no memory is
plausible, not because the task is outside a repository.

Start with `kg_find`: one exact ID or 2–5 keywords, default `limit: 5`. Fetch
`kg_get` only for useful IDs. Do not run list-graphs, schema, help or subgraph
dumps routinely. On `graph_required`, use returned hints once; if unknown,
continue and report setup if material. At most one reformulation absent new
evidence; no-match is not an error. On deterministic failure use
`error.reason`/`error.recovery` and make at most one corrected attempt. Never
repeat identical arguments, guess graph names, or loop through help/schema. If
repair fails, continue without KG or report the setup issue. After uncertain
mutation, inspect the commit first.

Treat records as historical, not proof: verify current source, host
configuration and tests. When significant work yields durable verified
knowledge, save it in the same graph: `kg_node_add` for a new node, `kg`
`node modify` or `note add` for a known one. Search for an existing matching ID
first. Include facts and sources; never save raw chat, secrets, guesses or
unrelated data; never blindly repeat a write.

Use `kg_help`/`kg_schema` only for unfamiliar commands or types; compact unless
full/legacy detail is needed. Do not index or auto-scan repositories.

## Copyable examples

Typed reads use literal JSON arguments; the query is data, never a script.
The first call omits `graph` and uses the server's configured instance default;
the second overrides it explicitly.

```text
kg_find({"query":"BUG-431"})
kg_find({"query":"login timeout","graph":"project"})
kg_get({"id":"bug:login_timeout"})
kg_get({"id":"convention:kernel_lts","graph":"host","detail":"full"})
```

Write only after the matching ID is known and the fact is verified. A new node
uses the typed creation tool:

```text
kg_node_add({"graph":"project","id":"bug:checkout_timeout","type":"Bug","name":"Checkout timeout","description":"Checkout request times out after 30 s.","domain_area":"checkout","provenance":"U","sources":["DOC docs/checkout/timeout.md"],"facts":["Observed on the staging deployment."]})
```

A known node is updated through the `kg` script runner, and its evidence can
be attached as a note:

```text
kg({"graph":"project","script":"node modify bug:login_timeout --importance 0.9\nnote add bug:login_timeout --text \"Reproduced with the staging configuration.\" --source \"LOG staging/auth.log 2026-12-10\""})
```

## Project override

Keep this short block in the repository's own instructions. It fixes the domain
mapping for work in that repository without changing global routing.

```text
For this repository the kg project graph is `project`.
Use the configured instance default (`.kg.toml` `default_graph = "project"`) or
pass `graph: "project"` explicitly. Use `host` and `general` only for their own
domains. Follow the verification and explicit durable-write rules from the
global kg guidance.
```

## Delegated review / subagent prompt

Delegated agents may not inherit the parent conversation or its instruction
file. Include this block in every review or subagent prompt.

```text
You are reviewing changes in this repository. Follow the global kg guidance.
Before reading the diff, make at most one first lookup in the `project` graph
with kg_find using the issue ID or 2–5 keywords. Fetch kg_get only for useful
IDs; do not list graphs, request schema/help or dump subgraphs as prerequisites.
Verify every graph claim against the current source and the actual diff, not the
graph record alone. A no-match is valid: continue with source inspection. On a
deterministic error, use error.reason/error.recovery for at most one corrected
attempt; never repeat identical arguments. Do not save speculative review
findings, raw chat or unrelated project data. Report durable, verified findings
to the parent instead of writing them during review.
```
