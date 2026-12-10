# 1. What Is kg-mcp

kg-mcp is an MCP interface for the kg knowledge graph, enabling structured read/write operations on nodes and edges.

## Graph scoping for MCP

For graph-scoped commands, pass the graph explicitly as the `kg` tool
argument. This is the preferred form:

```text
kg(graph: "fridge", script: "node find refrigerator")
```

If the `graph` argument is omitted, a graph-scoped operation must instead use
`use <graph>`, an explicit canonical graph prefix, or the server's configured
instance default graph. The instance default is resolved once when the MCP
server starts — `--graph NAME` first, then `KG_DEFAULT_GRAPH`, then
`default_graph` in the nearest `.kg.toml` to the server's startup directory —
and it never changes between requests. Prefer passing `graph` explicitly when
the target graph matters; use the configured default only when the server was
deliberately set up for that graph. Without any of those selections (`graph`,
`use <graph>`, a canonical prefix, or a configured instance default), the
operation is rejected with `graph_required`. For example:

```text
kg(script: "use fridge\nnode find refrigerator\nnode get concept:refrigerator")
kg(script: "graph fridge node find refrigerator")
```

`use <graph>` persists over later lines in the same script, so the first
example scopes both operations to `fridge`. Scope resets on every request: a
`use` in one request never leaks into the next. A bare `find refrigerator` or
`node find refrigerator` is only accepted when this server instance was
configured with a default graph — and that default also applies to graphless
writes, so pass `graph` explicitly to write anywhere else. Changing the
configuration (`--graph`, env var, or `.kg.toml`) requires restarting the MCP
server. The nearest-`.kg.toml` lookup uses the server process's startup
directory, not the chat's current directory.

On `graph_required`, the error's `recovery.graphs` lists at most five
selectable graph names (`available_total`/`omitted` give the full count).
Pick one explicitly and retry with it selected; never assume the first hint
was auto-selected.

## Domain routing and efficient use

Before a task with plausible prior knowledge, choose the configured graph for
its domain: the project graph for project bugs/features/architecture, the host
graph for this machine's configuration and troubleshooting, and the general
graph for reusable technical knowledge or decisions not tied to one project or
host. Names such as `project`, `host` and `general` are user configuration, not
built-in defaults. Skip KG only when no relevant memory is plausible, not
merely because the task is outside a repository.

Start with `kg_find` (one exact ID or 2–5 keywords, default `limit: 5`). The
default `match:"agent"` profile returns only exact-ID, exact-name/alias, or
direct-field/note ALL matches — no ranked or neighbor fallback, so an empty
page means no direct match; use `match:"ranked"` when broad relevance recall
matters more than precision. Fetch `kg_get` only for useful IDs. Do not run list-graphs, schema, help or
whole-subgraph dumps as routine prerequisites. A no-match search is a
successful empty page. Allow at most one reformulated query absent new
evidence. On a deterministic error, use `error.reason`/`error.recovery` for at
most one corrected attempt; never repeat identical arguments, guess graph
names, or loop through help/schema. If repair fails, continue without KG or
report the setup issue. After an uncertain mutation, inspect the commit before
any further write.

Treat graph records as historical context, not proof: verify current source,
host configuration and tests. After significant work, save durable verified
knowledge in the same relevant graph (`kg_node_add` for a new node, `kg`
`node modify` or `note add` for a known one) after checking for an existing
matching ID. Include concrete facts and traceable sources; never save raw chat,
secrets, guesses or unrelated data. Use `kg_help`/`kg_schema` only for
unfamiliar commands or types, and prefer their compact defaults.

# 2. Node and Edge Structure

### Node Fields

| Field | Status | Description | Example |
| --- | --- | --- | --- |
| `id` | Strictly Required | Unique node ID in format `<type_code>:snake_case`. | `concept:smart_fridge` |
| `name` | Strictly Required | Human-readable node name. | `Smart Fridge` |
| `node_type` | Strictly Required | Node category (see dictionaries below). | `Concept` |
| `description` | Strictly Required | Short explanation of the node. | `Connected refrigerator with inventory and cooling automation.` |
| `facts[]` | Strongly Recommended | Concrete statements about the node. | `{"Tracks item quantity and expiry dates."}` |
| `aliases[]` | Strongly Recommended | Alternative names for lookup. | `{"fridge", "refrigerator"}` |
| `sources[]` | Strictly Required | Source references using standard per-type formats (see source format cases below). | `{"SVN https://svnurl.abc/manuals/refrigerator-manual.doc 2.1 introduction page 5", "WIKI https://wikipage.abc", "CONVERSATION 2026-01-10 ai chat with user"}` |
| `domain_area` | Strictly Required | Functional area tag. | `kitchen_iot` |
| `provenance` | Strictly Required | Origin metadata using provenance dictionary values (see dictionaries below). | `D` |
| `confidence` | Strictly Required | Confidence score in range `0..1` (`0` = information is certainly false, `1` = information is certain). | `0.95` |
| `importance` | Strictly Required | Importance score in range `0..1` (`0` = negligible priority, `1` = critical priority). | `0.9` |
| `created_at` | Strictly Required | Creation timestamp. | `2026-04-10T12:30:00Z` |

### Edge Fields

| Field | Status | Description | Example |
| --- | --- | --- | --- |
| `source_id` | Strictly Required | ID of the source node in an edge. | `process:monitor_fridge_temperature` |
| `target_id` | Strictly Required | ID of the target node in an edge. | `datastore:fridge_telemetry_store` |
| `relation` | Strictly Required | Edge relation type (see dictionaries below). | `STORED_IN` |
| `detail` | Optional (Nice to Have) | Optional edge-level context. | `Temperature samples are stored every 5 minutes.` |

### Dictionaries and Source Formats

Node type dictionary: `Concept`, `Process`, `DataStore`, `Interface`, `Rule`, `Feature`, `Decision`, `Convention`, `Note`, `Bug`.

Edge relation dictionary: `HAS`, `STORED_IN`, `TRIGGERS`, `CREATED_BY`, `AFFECTED_BY`, `AVAILABLE_IN`, `DOCUMENTED_IN`, `DEPENDS_ON`, `TRANSITIONS`, `DECIDED_BY`, `GOVERNED_BY`, `USES`, `READS_FROM`.

Provenance dictionary: `U` = User input, `D` = Documentation, `A` = AI deduction. Legacy records may carry `G`; they remain readable as static data.

Source type dictionary: `URL`, `SVN`, `SOURCECODE`, `WIKI`, `CONFLUENCE`, `CONVERSATION`, `GIT_COMMIT`, `PULL_REQUEST`, `ISSUE`, `DOC`, `LOG`, `OTHER`.

Source format cases:
- `URL <URL> <OPTIONAL_DETAILS>`
- `SVN <URL> <OPTIONAL_DETAILS>`
- `SOURCECODE <URL_OR_PATH> <OPTIONAL_DETAILS>`
- `WIKI <URL> <OPTIONAL_DETAILS>`
- `CONFLUENCE <URL> <OPTIONAL_DETAILS>`
- `CONVERSATION <DATE> <OPTIONAL_WITH_WHOM>`
- `GIT_COMMIT <REPO_URL_OR_NAME> <COMMIT_SHA> <OPTIONAL_DETAILS>`
- `PULL_REQUEST <URL> <OPTIONAL_DETAILS>`
- `ISSUE <URL_OR_ID> <OPTIONAL_DETAILS>`
- `DOC <PATH_OR_URL> <OPTIONAL_DETAILS>`
- `LOG <SYSTEM_OR_PATH> <TIME_RANGE_OR_DETAILS>`
- `OTHER <REFERENCE> <OPTIONAL_DETAILS>`

Examples:
- `SVN https://svnurl.abc/manuals/refrigerator-manual.doc 2.1 introduction page 5`
- `WIKI https://wikipage.abc`
- `CONVERSATION 2026-01-10 ai chat with user`
- `GIT_COMMIT https://git.abc/fridge-platform.git a1b2c3d adjusted cooling thresholds`
- `PULL_REQUEST https://git.abc/fridge-platform/pull/245 review approved by ops`
- `ISSUE FRIDGE-431 compressor cycle too frequent`
- `DOC /docs/fridge/safety-guidelines.pdf chapter 3`
- `LOG telemetry/fridge-12.log 2026-01-10T10:00:00Z..2026-01-10T12:00:00Z`
- `OTHER vendor_email_2026-01-09 warranty clarification`

## 2.1 Examples (Best Practices)

Use these as reference patterns for high-quality, traceable graph data. All operations use the `kg` script runner. Call `kg_help <domain>` for full syntax.

### Create Node (Complete Metadata)

```json
{
  "tool": "kg",
  "arguments": {
    "graph": "fridge",
    "script": "node add concept:fridge_energy_profile --type Concept --name \"Fridge Energy Profile\" --description \"Model of daily and seasonal refrigerator energy behavior.\" --domain-area kitchen_iot --provenance D --confidence 0.93 --importance 0.88 --fact \"Average daily consumption is tracked per cooling mode.\" --fact \"Door-open frequency strongly impacts compressor cycles.\" --alias \"energy profile\" --alias \"fridge power model\" --source \"CONFLUENCE https://confluence.abc/display/FRIDGE/energy-model v3\" --source \"LOG telemetry/fridge-eu-17.log 2026-02-01..2026-02-07\" --source \"CONVERSATION 2026-02-12 ai chat with maintenance lead\""
  }
}
```

### Create Edge (Meaningful Relation + Detail)

```json
{
  "tool": "kg",
  "arguments": {
    "graph": "fridge",
    "script": "edge add process:compressor_control_loop TRIGGERS process:auto_defrost_scheduler --detail \"Defrost scheduler is triggered after compressor runtime threshold is exceeded.\""
  }
}
```

### Search (Discovery + Verification)

```json
{
  "tool": "kg",
  "arguments": {
    "graph": "fridge",
    "script": "node find \"energy profile compressor defrost\" \"kitchen_iot\" --full --output-size 1200"
  }
}
```

```json
{
  "tool": "kg",
  "arguments": {
    "graph": "fridge",
    "script": "node get concept:fridge_energy_profile --full --output-size 1200"
  }
}
```

### Why These Are Good Patterns

- Include full metadata (`description`, `domain_area`, `provenance`, `confidence`, `importance`, `created_at`).
- Add multiple atomic `facts[]` instead of one long paragraph.
- Add `aliases[]` with realistic synonyms used by different teams.
- Attach multiple `sources[]` with explicit, auditable context.
- Use edge `detail` to explain causal or operational meaning, not just restate relation.

### Review Then Fix (Knowledge Quality Loop)

Use the built-in review to find stale, incomplete or inconsistent knowledge,
then apply one explicit change at a time. Review never edits the graph, scans
source files or calls an AI provider.

```json
{
  "tool": "kg",
  "arguments": {
    "graph": "fridge",
    "script": "quality review --as-of 2026-05-01T00:00:00Z --limit 20 --json"
  }
}
```

The report contains `total_findings`, `counts_by_code` and ordered `findings`
with `code`, `severity`, `node_ids`, `edge_keys`, `evidence` and `question`.
Codes: `INVALID_REFERENCE`, `SCHEMA_VIOLATION`, `INVALID_VALIDITY_RANGE`,
`EXPIRED_VALIDITY`, `MISSING_DESCRIPTION`, `MISSING_FACTS`, `MISSING_SOURCE`,
`DUPLICATE_CANDIDATE`, `EDGE_GAP`.

Workflow:

1. Review with an explicit `--as-of` timestamp and inspect the evidence.
2. Ask the user or decide from evidence; do not guess semantic contradictions.
3. Apply one supported fix (`node modify`, `edge add`, merge/import).
4. Review again with the same `--as-of`; only the corrected finding should
   disappear. Unrelated findings and graph knowledge must remain intact.

`EXPIRED_VALIDITY` means `valid_to` is earlier than `as_of`; it does not mean
the fact was false. `DUPLICATE_CANDIDATE` requires confirmation before a merge.

# 3. Tools (6)

All kg operations are exposed through exactly six MCP tools: `kg`, `kg_find`, `kg_get`, `kg_help`, `kg_node_add`, `kg_schema`. Prefer `kg_find`/`kg_get` for simple typed reads — one call, no schema/help needed first. Call `kg_help <domain>` for detailed syntax and examples before unfamiliar operations. For graph-scoped calls, prefer the explicit `graph: "<name>"` argument.

| Tool | Purpose | Parameters |
| --- | --- | --- |
| `kg` | Execute one or more kg commands: find/get nodes, CRUD nodes/edges, explicit imports, graph create/stats, audit. | `graph?` (string, preferred graph selector), `script` (string), `mode?` (`best_effort`\|`strict`), `debug?` (bool), `response_mode?` (`compact`\|`legacy`, default `compact`), `budget_bytes?` (1024..=32768, default 4096) |
| `kg_find` | Typed literal search in one graph; omit `graph` for the configured default (`KG_DEFAULT_GRAPH`/`.kg.toml`). | `query` (required), `graph?`, `limit?` (1..=20, default 5), `offset?`, `match?` (`agent` default\|`ranked`\|`any`\|`all`\|`phrase`\|`exact-id`), `include_features?` (default true in agent mode, false otherwise), `detail?` (`compact`\|`full`), `budget_bytes?` (512..=16384, default 1200) |
| `kg_get` | Typed fetch of one node by id from one graph. | `id` (required), `graph?`, `detail?` (`compact`\|`full`), `budget_bytes?` (512..=16384, default 3000) |
| `kg_node_add` | Create one node with typed, literal fields (create-only, no upsert). Duplicate id → `conflict`; uncertain durability is reported, never retried. | `graph?`, `id`, `type`, `name`, `description`, `domain_area`, `provenance`, `sources` (nonempty), `confidence?` (0..1, default 0.8), `importance?` (0..1, default 0.5), `created_at?`, `valid_from?`, `valid_to?`, `facts?`, `aliases?` |
| `kg_help` | Return a concise domain synopsis with current examples. | `domain` (string): `node`, `edge`, `graph`, `schema`, `kql`, `batch`, `script`, `all`; `response_mode?`, `budget_bytes?` (default 2048) |
| `kg_schema` | Return the live schema summary or one typed section. | `section?` (`summary`\|`types`\|`relations`\|`edge_rules`), `response_mode?`, `budget_bytes?` (default 2048) |

### Response Budgets

- `response_mode` defaults to `compact` for `kg`, `kg_help` and `kg_schema`. Compact responses fit the documented serialized-result budget, cap typed read collections at 20 rows, keep accurate `total`/`returned`/`omitted` counts, and omit raw command/stdout echoes. `--full`/`--limit` do not bypass the cap.
- Every mutation/export receipt, commit state, warning code, error and canonical changed ID is mandatory and never truncated. If receipts alone exceed the budget, the result carries `budget_exceeded: true`; never retry the write.
- If a read-only result cannot fit, the tool returns `response_budget_too_small` with executed/failed counts and a recovery hint. Split the script or raise `budget_bytes`; do not assume success.
- `response_mode: "legacy"` restores the previous full shapes and detail. It cannot be combined with `budget_bytes` or a schema `section`.
- Compact scripts reject more than 64 non-comment steps before execution; use legacy mode only when the larger response is genuinely needed.


### Recommended Defaults

- Start with `kg_find` and use `kg_get` for useful IDs; schema/help are not prerequisites for a routine read.
- Call `kg_help(domain="node")` or `kg_help(domain="edge")` only for unfamiliar operations or field syntax.
- Use `kg` for all execution and pass `graph: "<name>"` for graph-scoped scripts. Multi-step flows (find → get → modify) go in one script call.
- Search is deterministic: ranking depends only on the graph, the query and explicit settings such as importance. There is no feedback line, nudge or `requires_feedback` field; remove such legacy lines from scripts.
- Knowledge enters the graph only through explicit CRUD or import commands. Source references are stored strings and never trigger filesystem reads, directory scans, code-symbol extraction or document-section generation.
- The portable instruction template is [`docs/agents-kg-template.md`](../../docs/agents-kg-template.md), including a delegated review/subagent prompt.
