# MCP Server Reference

`kg-mcp` is a native MCP stdio server built with [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk). It exposes all kg operations as MCP tools.

If you are new to MCP, start with `kg-mcp` as a local stdio process (no network service needed).

## Quick start

1. Ensure `kg-mcp` is installed and runnable.
2. Add it to your MCP client config.
3. Restart the client and verify tools appear.
4. Run a simple typed read first: `kg_find` with an exact ID or 2–5 keywords, then `kg_get` only for useful IDs.

Call `kg_schema` or `kg_help <domain>` (domains: `node`, `edge`, `graph`, `schema`, `kql`, `batch`, `script`, `all`) only for unfamiliar commands or types; they are not prerequisites for a routine read. For graph-scoped calls, prefer the explicit `graph` argument. Use `kg_help <domain>` for detailed syntax and examples.

Example first command through MCP tool (the explicit `graph` argument is preferred):

```text
kg_find(query: "refrigerator", graph: "fridge")
```

Graph routing is a workflow choice, not automatic classification. See [Portable agent guidance](agents-kg-template.md) for the project/host/general template, retry bound, verification and explicit durable-write policy.

## Running

```sh
./target/release/kg-mcp    # binary
cargo run --bin kg-mcp      # from source
./target/release/kg-mcp --graph host   # optional: instance default graph (see below)
```

Tip: during local development, prefer `cargo run --quiet --bin kg-mcp` in client config.

## Client Config

### OpenCode / Claude Desktop

```json
{
  "mcpServers": {
    "kg": {
      "command": "/absolute/path/to/kg-mcp"
    }
  }
}
```

### Development mode

```json
{
  "mcpServers": {
    "kg": {
      "command": "cargo",
      "args": ["run", "--quiet", "--bin", "kg-mcp"]
    }
  }
}
```

## MCP Registry Publishing

This repository includes a top-level `server.json` for `mcp-publisher` and publishes MCP Registry metadata from version tags via `.github/workflows/publish-mcp.yml`.

Because the official registry does not currently support Cargo crates as a package type, the published entry currently uses repository metadata plus `websiteUrl` instead of pretending that `kg-mcp` is an `npm` or `pypi` package.

Installation stays the same:

- GitHub release binaries
- `install.sh`
- local `cargo run --bin kg-mcp` during development

## Tools (6)

All kg operations are exposed through exactly **six tools**: `kg`, `kg_find`, `kg_get`, `kg_help`, `kg_node_add`, `kg_schema`. The `kg` script runner handles node/edge CRUD, explicit imports, graph management, stats and audit. `kg_find` and `kg_get` are typed one-call reads. `kg_node_add` creates one node with typed fields. `kg_help` provides on-demand documentation with examples. `kg_schema` returns the live schema. Typed tools omit `graph` to use the server's immutable instance default (startup `--graph` > `KG_DEFAULT_GRAPH` > nearest `.kg.toml` `default_graph`; restart to change).

### Choosing a graph

Select the configured graph that matches the task domain: the project graph
for project bugs/features/architecture, the host graph for this machine's
configuration and troubleshooting, and the general graph for reusable
technical knowledge or decisions not tied to one project or host. Names such
as `project`, `host` and `general` are user configuration, not built-in
defaults. The server never infers intent from the repository or conversation;
an explicit `graph` argument overrides the instance default, and omitted
`graph` uses that default. Do not search or write across graphs unless needed,
and skip KG only when no relevant memory is plausible.

Start with `kg_find` (one exact ID or 2–5 keywords, default `limit: 5`) and
fetch `kg_get` only for useful IDs. A no-match page is successful, not an
error. Allow at most one reformulation absent new evidence. On a deterministic
error use `error.reason`/`error.recovery` for at most one corrected attempt;
never repeat identical arguments, guess graph names, or loop through
help/schema. Treat graph records as historical context and verify current
source, host configuration and tests. Publish durable verified findings
explicitly in the same relevant graph after significant work, avoiding
duplicate IDs; never blindly repeat a write. The copyable project/global and
delegated review template is [`agents-kg-template.md`](agents-kg-template.md).

### `kg_find` — Typed search

One-call literal search; no prior `kg_schema`/`kg_help` call needed. The query is data, never parsed as script.

```text
kg_find(query: "fridge")
kg_find(query: "fridge wifi", graph: "fridge", limit: 10, offset: 0, match: "ranked", include_features: false, detail: "compact", budget_bytes: 1200)
```

Parameters: `query` (required, trimmed, nonempty, ≤512 UTF-8 bytes), `graph` (optional; omit to use `KG_DEFAULT_GRAPH` or `default_graph` in `.kg.toml`), `limit` (1..=20, default 5), `offset` (≥0, default 0), `match` (`agent`|`ranked`|`any`|`all`|`phrase`|`exact-id`, default `agent`), `include_features` (bool; default true in agent mode, false otherwise — an explicit value always wins), `detail` (`compact`|`full`, default `compact`), `budget_bytes` (512..=16384, default 1200).

The default `agent` profile is deterministic and high-precision: a syntactically valid canonical (or legacy) ID is resolved exactly and returns only that node (unknown canonical IDs return an empty page — no fuzzy rescue; ambiguous IDs are a conflict error). Otherwise exact whole name/alias matches rank first, then nodes whose direct fields or attached notes satisfy ALL query term groups; within a tier, score descends then canonical ID ascends. There is no ranked or neighbor fallback: no direct match means a successful empty page. Agent hits carry `match_reason` (`exact_id`|`exact_name_or_alias`|`direct_all`); scores stay on the existing scale and are not confidence values. Pass `match:"ranked"` for the previous ranked behavior and relevance ordering.

`budget_bytes` bounds the UTF-8 bytes of the complete compact JSON tool result — the text content copy, `structuredContent` and `isError` — excluding the JSON-RPC envelope. Bytes are not tokens; no tokenizer is involved. The text and `structuredContent` fields serialize the same compact DTO, so the mirrored copies both count toward the budget and neither is a verbose second rendering.

Success: `{status:"ok", graph, matched_total, total, returned, offset, truncated, truncated_fields?, next_offset?, hits:[{id,name,type,score,origin,match_reason?,description?,facts?,aliases?,omitted?}]}`. Hits are a ranked prefix of the eligible page: an earlier hit is never skipped to fit a later one, and `returned` is the number actually transmitted. `total` is all eligible hits before this page and `next_offset` advances by exactly `returned` when more remain. Canonical ids, scores, counts, status and graph are never partially truncated.

`compact` transmits each hit's identity plus a description excerpt of at most 160 UTF-8 bytes. `full` additionally adds fact and alias excerpts in rank order. Only names, descriptions, facts, aliases and note bodies are shortened, always at UTF-8 scalar boundaries; `truncated_fields` lists the paths that were shortened (for example `hits[0].description`), and per-hit `omitted` gives exact counts of dropped facts/aliases. `truncated` is true whenever the budget or detail level omitted or shortened anything. If the mandatory identity of the first hit cannot fit the budget, the call is an `invalid_argument` error with `reason:"response_budget_too_small"` instead of a successful empty or non-advancing page. A no-match search is a successful empty page, not an error. Errors are typed `isError` DTOs (`invalid_argument`/`graph_required`/`not_found`) with the same JSON in text and `structuredContent`, themselves bounded to the requested budget. Read-only: graph bytes are unchanged.

### `kg_get` — Typed node fetch

```text
kg_get(id: "concept:refrigerator")
kg_get(id: "concept:refrigerator", graph: "fridge", detail: "full", budget_bytes: 3000)
```

Parameters: `id` (required, nonblank; existing CLI get normalization applies), `graph` (optional default as above), `detail` (`compact` default: identity, description excerpt, up to 2 facts, up to 1 source, no related nodes; `full`: remaining facts and sources, aliases, metadata, attached notes and direct incident relations, one hop), `budget_bytes` (512..=16384, default 3000).

The same byte budget and mirror rules as `kg_find` apply. Success: `{status:"ok", graph, truncated, truncated_fields?, node:{id,name,type,description?,facts?,sources?,aliases?,domain_area?,provenance?,confidence?,importance?,created_at?,valid_from?,valid_to?,notes?,relations?,omitted?}}`. Source and provenance ids are never truncated; when a collection does not fit, `node.omitted` reports exact counts of the dropped entries and `truncated_fields` names shortened display strings. A budget too small for the mandatory node identity is the same coded `response_budget_too_small` error. Missing id is `not_found` (`reason:"node_not_found"`). Read-only.

### `kg` — Script runner

The script runner has its own compact default and budget (see below). Use
`response_mode: "legacy"` when a response must be complete regardless of size;
legacy scripts such as `find <query> --full` keep their established fields,
commit and error semantics and are never silently truncated. Use
`kg_find`/`kg_get` for agent-facing typed reads that stay within a byte budget.

Execute one or more kg commands separated by `;` or newlines. Lines starting with `#` are comments. Ranking uses only the current graph, the query and explicit settings; there is no feedback protocol or learning state.

Parameters: `graph` (string, optional and preferred for graph-scoped scripts), `script` (string), `mode` (`best_effort`|`strict`, default `best_effort`), `debug` (bool, optional), `response_mode` (`compact`|`legacy`, default `compact`) and `budget_bytes` (1024..=32768, default 4096).

#### Compact responses and explicit legacy expansion

`kg`, `kg_help` and `kg_schema` default to `response_mode: "compact"`.
Compact scripts keep every authoritative mutation/export receipt, commit
state, warning code, error and canonical changed ID, but omit redundant raw
command/stdout echoes and bound optional read payloads. Typed read collections
keep at most 20 rows per step; `total`, `returned` and `omitted` stay accurate.
`--full` and `--limit` do not bypass the transport budget. The complete
serialized `CallToolResult` (text plus `structuredContent`, excluding the
JSON-RPC envelope) fits the budget unless mandatory receipts alone overflow.

Pass `response_mode: "legacy"` to receive the previous unrestricted shapes.
`budget_bytes` and schema `section` cannot be combined with legacy mode.
When read-only metadata cannot fit, compact mode returns an actionable
`response_budget_too_small` result with executed/failed counts and the first
error code; it never claims success or reruns the script. If mandatory write or
export receipts alone exceed the budget, all receipts are returned with
`budget_exceeded: true` — this is the only overflow exception, and the write is
never repeated or hidden. Compact mode rejects scripts with more than 64
non-comment steps before execution; legacy mode remains the escape hatch.


#### Graph scoping

Pass `graph: "<name>"` explicitly to `kg` for graph-scoped commands. The
argument is the preferred way to select a graph and applies to graph-scoped
lines in the script:

```text
kg(graph: "fridge", script: "node find refrigerator --output-size 1200; node get concept:refrigerator --full")
```

If `graph` is not supplied, a graph-scoped operation can instead select its
graph in the script with `use <graph>`, with an explicit canonical graph
prefix, or — when this server instance was configured with one — via the
instance default graph described below. Otherwise the operation is rejected
with `graph_required`; there is no heuristic fallback graph.
For example, these are valid alternatives:

```text
kg(script: "use fridge; node find refrigerator; node get concept:refrigerator")
kg(script: "graph fridge node find refrigerator")
kg(script: "node find refrigerator")   // only with a configured instance default
```

`use <graph>` persists for all later lines in the same script, so one `use`
line can scope multiple operations. Scope resolves per line in this priority
order: an explicit canonical prefix (`kg beta node ...`) for that line, then
the script's current `use` selection, then the top-level `graph` argument,
then the configured instance default. A bare graph-scoped command such as
`kg(script: "node find refrigerator")` is rejected when none of these
selection mechanisms is present.

#### Configured instance default graph

An MCP server instance may resolve one immutable default graph at startup,
so graphless requests work without repeating `graph`/`use` selection
everywhere. Resolution happens once, before serving, from the server
process's startup working directory, in this priority order:

1. `kg-mcp --graph NAME`
2. `KG_DEFAULT_GRAPH=NAME` in the server environment (works with no
   `.kg.toml` at all)
3. `default_graph = "NAME"` in the nearest ancestor `.kg.toml`

A typical multi-graph setup keeps a host-wide default in `$HOME/.kg.toml`
and a nearer project default that shadows it for project-launched servers:

```toml
# $HOME/.kg.toml
default_graph = "host"
```

```toml
# /path/to/project/.kg.toml
default_graph = "eyg"
```

The names above are examples only; any graph (or `[graphs]` alias) name works.
Equivalent client configurations:

```json
{
  "mcpServers": {
    "kg": {
      "command": "/absolute/path/to/kg-mcp",
      "args": ["--graph", "host"]
    }
  }
}
```

```json
{
  "mcpServers": {
    "kg": {
      "command": "/absolute/path/to/kg-mcp",
      "env": { "KG_DEFAULT_GRAPH": "host" }
    }
  }
}
```

Behavior and limits:

- The default is a deliberate administrator choice, not a guess: it applies
  to graphless **writes** as well as reads. To write to a reusable
  cross-project graph from a project-default server, pass it explicitly,
  e.g. `kg(graph: "general", script: "add concept:note --name \"…\"")`.
- Nearest-`.kg.toml` lookup is relative to the MCP subprocess's **startup**
  directory. If the client launches the server in `$HOME` even for a project
  task, the default stays `host`; the agent must then pass `graph`
  explicitly or use a project-configured instance. The server never infers a
  graph from the chat's later `cwd`, a directory basename, or a graph-list
  heuristic.
- Because the env var outranks `.kg.toml`, do not set a global
  `KG_DEFAULT_GRAPH` when nearer project configs should win.
- A supplied blank or invalid `--graph`/`KG_DEFAULT_GRAPH`/`default_graph`
  value, or an unreadable/malformed `.kg.toml` when it is consulted, fails
  startup with an error on stderr (never on MCP stdout) instead of falling
  back to another graph. When a higher-priority source supplies the value,
  lower sources are not read at all.
- There is no existence check at startup: a missing default graph reports
  `not_found` per graph-scoped operation (without falling back to any other
  graph), while global operations — `list graphs`, `kg graph create …` —
  keep working, so the missing graph can still be created.
- The default never changes between requests and restarts are required to
  pick up `--graph`, env, or `.kg.toml` changes.
- With no flag, env var, or config default, behavior is unchanged:
  graph-scoped commands without a selection fail with `graph_required`.

For example, a find-then-get flow can use the same explicit graph argument for
every graph-scoped line:

```text
kg(graph: "fridge", script: "node find refrigerator --output-size 1200; node get concept:refrigerator --full")
```

The shell tool passes normal CLI flags through unchanged. For read/search flows it mirrors the CLI surface for `node find`, `node get`, and `kql`, including `--output-size`, `--limit`, `--mode`, and `--full`.

#### Typed step results

`structuredContent.steps` is the machine-readable view of the same results as
the text content. In compact mode (the default) each step contains `index`,
`kind`, `status` (`ok`/`error`), `ok`, `graph` when applicable, typed `data`,
and `error` for a failed step. Raw `command`/`cmd` echoes and duplicate
`stdout` are omitted; optional read payloads that did not fit carry
`data_omitted: "budget"`. Mutation steps always carry `commit`
(`{"status":"committed"}`, plus `warnings` when optional derived data such as
the event log could not be written) and their complete typed receipt.

Explicit `response_mode: "legacy"` restores the previous step shape, including
the compatibility fields `command`, `cmd`, `kind`, `ok` and `stdout`.


Legacy step shape:

```json
{
  "steps": [
    {
      "index": 0,
      "command": "find refrigerator",
      "cmd": "find refrigerator",
      "kind": "kg",
      "status": "ok",
      "ok": true,
      "graph": "fridge",
      "data": {
        "kind": "find",
        "queries": [
          { "query": "refrigerator", "total": 2, "shown": 2,
            "nodes": [{ "id": "concept:refrigerator", "score": 1020 }] }
        ]
      },
      "stdout": "? refrigerator (2)\n..."
    }
  ]
}
```

Stable error codes are `invalid_argument`, `graph_required`, `not_found`,
`validation`, `conflict`, `io`, `internal` and `durability_uncertain`:

```json
{ "status": "error", "ok": false,
  "error": { "code": "not_found", "message": "node not found: concept:missing" } }
```

Failed steps may also carry a typed `reason` and one bounded `recovery`
action (`{action, example?, graphs?, available_total?, omitted?,
discovery_unavailable?}`, serialized to at most 512 bytes). For
`graph_required` and `graph_not_found`, `graphs` holds at most five complete
selectable graph names (the serialized names array is at most 256 UTF-8
bytes; names are dropped whole, never truncated), `available_total` is the
full selectable count, and `omitted = available_total - graphs.len()`. When
discovery itself fails the error code stays `graph_required`/`not_found`,
`discovery_unavailable: true` is set, and no names or counts are invented;
an empty inventory reports `available_total: 0`. Hints never select a graph:
pass a matching `graph`, `use <graph>`, or configure a default explicitly.
Graph discovery (`list graphs`, CLI `kg list`, `kg://graphs`) advertises only
readable graphs at the path resolution selects, honoring configured aliases;
invalid candidates are skipped with bounded `invalid_graph_candidate`
warnings.
The stable `code` values never change; `reason`/`recovery` are additive:

| `reason` | Typical `code` | `recovery.action` |
|---|---|---|
| `invalid_syntax` | `invalid_argument` | `correct_arguments` |
| `missing_field` | `validation` | `correct_arguments` |
| `invalid_value` | `validation` | `correct_arguments` |
| `unsupported_command` | `invalid_argument` | `correct_arguments` |
| `graph_required` | `graph_required` | `select_graph` |
| `graph_not_found` | `not_found` | `select_graph` (with bounded `graphs` hints) |
| `node_not_found` | `not_found` | `check_existing_node` |
| `duplicate_id` | `conflict` | `check_existing_node` |
| `durability_uncertain` | `durability_uncertain` | `inspect_commit` |

Recognized SCL syntax errors (unknown flag, malformed quoting, missing
required argument on a known verb) are reported as SCL errors and never fall
through to canonical CLI parsing. Only an unrecognized first token uses the
canonical fallback; valid canonical commands such as `kg <graph> node find …`
keep their prior behavior. A search with no matches is a successful step,
not an error. Recovery never guesses a graph, never executes a replacement
command, and never suggests blindly repeating a mutation: after `conflict`
or `durability_uncertain`, inspect the existing node / commit outcome first.
Repair a deterministic failure once with corrected arguments; do not repeat
the identical failing call.

#### Migrating from the removed `kg_command` tool

Older clients may reference a `kg_command` tool. It is not registered by
current `kg-mcp` — `tools/list` advertises exactly `kg`, `kg_find`, `kg_get`,
`kg_help`, `kg_node_add` and `kg_schema` — and it is intentionally not
reintroduced as a duplicate shell/argv tool. Migrate as follows:

- `kg_command` with command arguments → `kg` with `script` set to the same
  SCL or canonical lines (semicolon/newline separated), plus the top-level
  `graph` argument when the commands are graph-scoped.
- `kg_command --help` → `kg_help` with `domain: "node"` (or `"all"`).
- `kg_node_add` is registered: prefer it for literal create-only node
  creation (see below); canonical `kg <graph> node add …` via `kg` remains
  supported with identical semantics.

Calling an unregistered tool name is an MCP protocol error, distinct from a
semantic tool failure (which is a typed `isError` result). Transport-level
parameter validation (for example an invalid `mode`) likewise stays a
protocol invalid-params error.

CLI and MCP execute the same normalized command and result types. `find`,
`get`, `stats`, validation and node/edge/note writes expose typed data; other
commands keep their established text contract as the presentation of a typed
`text` result. MCP never reconstructs IDs or scores by scraping text.

#### Modes, scope and commits

- `mode` applies to the script: `best_effort` (default) continues after a
  failed step; `strict` stops at the first failed step. Both keep every
  previously committed mutation and report the failed step as `error`;
  neither rolls back the whole script.
- The SCL `strict` directive is different: it disables field-inference
  defaults for following SCL lines. It does not change script stop mode.
- `graph` is the default scope. `use <graph>` changes it for later lines in
  this script only. An explicit canonical prefix (`kg beta node ...`) applies
  to that line only; it does not change the scope for later lines.
- Scope never leaks between MCP requests. A new request with no `graph`,
  `use` or explicit canonical prefix uses the configured instance default
  when one was resolved at startup; otherwise it fails graph-scoped commands
  with `graph_required` without mutating anything.

### `kg_node_add` — Typed node creation

Creates exactly one node from typed JSON fields. This is the one-call create
path: field values are literal data (quotes, spaces, semicolons and newlines
are stored verbatim — nothing is parsed as a script or shell). It never
upserts: a duplicate id is a `conflict` error, and an uncertain durability
outcome is reported as `durability_uncertain`, never silently retried.

Required fields: `id` (with matching type marker, e.g. `concept:fridge`),
`type`, `name`, `description`, `domain_area`, `provenance` (`U`/`D`/`A`/`G`),
and `sources` (nonempty array of nonblank source references such as
`"DOC docs/fridge.md"`). Optional: `graph` (explicit scope wins; omit to use
the server's configured default graph — an explicit graph never falls back
to another), `confidence` (0..1, default 0.8), `importance` (0..1, default
0.5), `created_at` (`YYYY-MM-DDTHH:MM:SSZ`, default current UTC),
`valid_from`/`valid_to` (`YYYY-MM-DD` or UTC timestamp), `facts` and
`aliases` (string arrays, default empty). Unknown fields, wrong types,
out-of-range numbers and invalid dates are rejected before any mutation
with a coded `not_committed` error — no source is invented and no type is
inferred.

```json
{
  "graph": "fridge",
  "id": "concept:smart_fridge",
  "type": "Concept",
  "name": "Smart Fridge",
  "description": "A fridge that reports itself; semicolons are literal",
  "domain_area": "kitchen",
  "provenance": "U",
  "sources": ["DOC docs/fridge.md"],
  "confidence": 0.9,
  "importance": 0.8,
  "created_at": "2026-01-01T00:00:00Z",
  "facts": ["keeps food cold"],
  "aliases": ["smart fridge"]
}
```

Success receipt (`structuredContent`; the text content is the same DTO
rendered, carrying the normalized id):

```json
{
  "status": "ok",
  "graph": "fridge",
  "id": "concept:smart_fridge",
  "operation": "node.add",
  "commit": { "status": "committed" },
  "warnings": []
}
```

Errors are typed tool results (`isError: true`, not protocol errors) with
`error.code`/`reason`/`recovery` and `commit.status` (`not_committed` or
`durability_uncertain`) — e.g. a duplicate id:

```json
{
  "status": "error",
  "graph": "fridge",
  "id": "concept:smart_fridge",
  "error": {
    "code": "conflict",
    "reason": "duplicate_id",
    "message": "node … already exists …",
    "recovery": { "action": "check_existing_node" }
  },
  "commit": { "status": "not_committed" },
  "warnings": []
}
```

After creation, inspect or update the node through `kg` (`node get`,
`node modify`), and attach a note with the legacy command:

```text
kg(graph: "fridge", script: "note add concept:smart_fridge --text \"serviced 2026-01-05\"")
```

### `kg_help` — Dynamic documentation

Returns a concise, domain-specific synopsis with minimal current examples. Use
this before unfamiliar operations. Call `kg_help` with
`response_mode: "legacy"` for the full previous manual, and `domain: "all"` for
the complete reference.

Parameters: `domain` (string), `response_mode` (`compact`|`legacy`, default
`compact`), `budget_bytes` (1024..=32768, default 2048). Compact responses fit
the budget and point to the explicit legacy expansion; an unknown domain is an
actionable `invalid_argument` result listing the available domains.

| Domain | Covers |
|--------|--------|
| `node` | find, get, add, modify, remove, batch add — field reference, source formats, provenance |
| `edge` | add, batch add (dry-run), remove — relation dictionary |
| `graph` | create, stats, check, audit, quality, gap-summary — including read-only `quality review` |

### Knowledge review

`quality review` aggregates existing validation and quality signals into a
bounded, evidence-based report. It is read-only: it never edits the graph,
scans source files, merges duplicates or calls an AI provider.

```text
kg(graph: "fridge", script: "quality review --as-of 2026-05-01T00:00:00Z --limit 20 --json")
```

- `--as-of` is required and must be RFC3339 UTC (`YYYY-MM-DDTHH:MM:SSZ`), so
  repeated reviews are reproducible.
- `--limit` must be positive and is applied after deterministic sorting;
  `total_findings` and `counts_by_code` describe the full result.
- Finding codes: `INVALID_REFERENCE`, `SCHEMA_VIOLATION`,
  `INVALID_VALIDITY_RANGE`, `EXPIRED_VALIDITY`, `MISSING_DESCRIPTION`,
  `MISSING_FACTS`, `MISSING_SOURCE`, `DUPLICATE_CANDIDATE`, `EDGE_GAP`.
- Severity order is `error`, `warning`, `info`; within a severity, findings are
  ordered by code, subject IDs and evidence.
- Each finding carries explicit `evidence` and a deterministic `question`.
  Review reports what the stored data says; it does not claim an expired or
  incomplete record is false.
- To correct a finding, apply a normal CRUD, merge or import command, then
  review again with the same `--as-of` to confirm only the targeted finding
  disappeared.

Internal metadata nodes and generated records are excluded. Deep source-file
checks are not run, so a review is safe on a machine without the source tree.

### Shared explicit search

`node find` accepts opt-in flags that use the same shared search contract as the
CLI. Default ranked behavior and its JSON shape are unchanged when no new flag
is supplied.

```text
kg(node find "HTTP 401" --match all --json)
```

- `--match ranked|any|all|phrase|exact-id|agent`: ALL requires one match per term
  group across direct fields; PHRASE requires contiguous literal atoms within
  one field; EXACT-ID resolves a stored ID (legacy prefixes included); AGENT is
  the deterministic profile below (the `kg_find` default; CLI default stays
  `ranked`).
- `--exclude <phrase>` (repeatable): literal PHRASE exclusion over direct fields.
- `--type/--domain/--provenance/--min-importance/--min-confidence/--valid-at`:
  metadata and validity filters applied after scoring.
- `--sort score|importance|confidence|created-at|connections`, `--offset N`:
  deterministic ordering and paging.
- `--exclude-features`, `--include-metadata`, `--explain summary|full`
  (or `--debug-score`): visibility and bounded score diagnostics.
- Results carry `matched_total`, `total`, `returned`, `offset`, term `groups`,
  `score_origin` (`lexical`/`rule_only`/`exact_id`) and optional summaries.
  Explicit match flags are rejected with `--mode vector`.

| `schema` | node types, ID format, edge rules, legacy G-prefix records |
| `kql` | KQL query language syntax and examples |
| `batch` | node/edge batch modes (atomic vs best_effort), on_conflict=skip, dry-run |
| `script` | multi-command syntax, separators, comments, mode selection |
| `all` | complete reference (all domains combined) |

### `kg_schema` — Live schema

Returns the live schema. Compact summary (the default) includes valid node
types, relations and ID-prefix mapping plus the section index, without the full
edge-rule matrix.

Parameters: `section` (`summary`|`types`|`relations`|`edge_rules`, default
`summary`), `response_mode` (`compact`|`legacy`, default `compact`),
`budget_bytes` (1024..=32768, default 2048). Typed sections list complete
entries and, when a budget is too small, omit whole entries with truthful
counts — never partially truncated IDs. Explicit legacy returns the previous
full schema shape and cannot be combined with `section`.

### Usage flow

```
kg_find(query: "compressor", graph: "fridge")  → one direct typed search
kg_get(id: "concept:compressor", graph: "fridge") → fetch only useful IDs
kg(graph: "fridge", script: "node modify concept:compressor --importance 0.9") → explicit write
```

Use `kg_schema()` or `kg_help(domain: "node")` only when an operation or field
type is unfamiliar. Routine reads do not require a schema/help/stats call first.

## Resources

Static resources (fixed URIs):
- `kg://cwd` — current working directory
- `kg://graphs` — discovered graph files

Resource template (parameterized URI):
- `kg://graph/{name}` — graph stats summary for a given graph

## Prompts

- `kg_workflow_prompt` — template for planning safe multi-step edits (discover → mutate → verify)
- `kg_collaborative_prompt` — collaborative graph improvement session: analyzes gaps and works with the user to fill them

Ready-to-copy ingestion prompt: [`docs/ai-prompt-graph-from-docs.md`](ai-prompt-graph-from-docs.md)

## Common issues

- Tools not visible in client: verify the configured absolute command path is
  executable, read `serverInfo.version` from the MCP `initialize` response and
  `tools/list` (expect exactly the six names above), then restart the client
  after an upgrade. A client can cache the previous tool registry.
- A `feedback ...` line or a former `--skip-feedback`/`--with-feedback` flag is
  rejected as unsupported; remove it from the script or flags.
- Unexpected graph format behavior: check whether runtime is using default `.kg` mode or `--legacy` JSON mode.

See also: [`docs/troubleshooting.md`](troubleshooting.md)
