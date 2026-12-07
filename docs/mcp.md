# MCP Server Reference

`kg-mcp` is a native MCP stdio server built with [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk). It exposes all kg operations as MCP tools.

If you are new to MCP, start with `kg-mcp` as a local stdio process (no network service needed).

## Quick start

1. Ensure `kg-mcp` is installed and runnable.
2. Add it to your MCP client config.
3. Restart the client and verify tools appear.
4. Run a simple tool call: `kg_schema` to inspect valid types/relations, `kg_help` with a domain for examples, then `kg` to execute.

Start with `kg_schema` so you can see valid relations, allowed source/target types, and ID prefixes before mutating the graph. Call `kg_help <domain>` (domains: `node`, `edge`, `graph`, `schema`, `kql`, `feedback`, `batch`, `script`, `all`) for detailed syntax and examples.

Example first command through MCP tool (the explicit `graph` argument is preferred):

```text
kg(graph: "fridge", script: "node find refrigerator")
```

## Running

```sh
./target/release/kg-mcp    # binary
cargo run --bin kg-mcp      # from source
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

## Tools (3)

All kg operations are exposed through **3 tools**. The `kg` script runner handles node/edge CRUD, graph management, stats, audit, and feedback. `kg_help` provides on-demand documentation with examples. `kg_schema` returns the live schema.

### `kg` — Script runner

Execute one or more kg commands separated by `;` or newlines. Lines starting with `#` are comments. Feedback lines (`uid=...`) are buffered and flushed before the next non-feedback command.

Parameters: `graph` (string, optional and preferred for graph-scoped scripts), `script` (string), `mode` (`best_effort`|`strict`, default `best_effort`), `debug` (bool, optional).

#### Graph scoping

Pass `graph: "<name>"` explicitly to `kg` for graph-scoped commands. The
argument is the preferred way to select a graph and applies to graph-scoped
lines in the script:

```text
kg(graph: "fridge", script: "node find refrigerator --output-size 1200; node get concept:refrigerator --full")
```

If `graph` is not supplied, every graph-scoped operation must select its graph
in the script with `use <graph>` or with an explicit canonical graph prefix.
Otherwise the operation is rejected; there is no implicit fallback graph.
For example, these are valid alternatives:

```text
kg(script: "use fridge; node find refrigerator; node get concept:refrigerator")
kg(script: "graph fridge node find refrigerator")
```

`use <graph>` persists for all later lines in the same script, so one `use`
line can scope multiple operations. A bare graph-scoped command such as
`kg(script: "node find refrigerator")` is rejected when none of these three
selection mechanisms is present.

For example, a feedback flow can use the same explicit graph argument for
every graph-scoped line:

```text
kg(graph: "fridge", script: "node find refrigerator --output-size 1200; uid=abc123 YES; node get concept:refrigerator --full")
```

The shell tool passes normal CLI flags through unchanged. For read/search flows it mirrors the CLI surface for `node find`, `node get`, and `kql`, including `--output-size`, `--limit`, `--mode`, and `--full`.

### `kg_help` — Dynamic documentation

Returns detailed manual with examples for a given domain. Use this before unfamiliar operations.

Parameters: `domain` (string).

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

| `schema` | node types, ID format, edge rules, G-prefix conventions |
| `kql` | KQL query language syntax and examples |
| `feedback` | YES/NO/NIL/PICK lines, passive feedback, feedback-required flow |
| `batch` | node/edge batch modes (atomic vs best_effort), on_conflict=skip, dry-run |
| `script` | multi-command syntax, separators, comments, mode selection |
| `all` | complete reference (all domains combined) |

### `kg_schema` — Live schema

Returns valid node types, relations, ID prefixes, and edge rules. No parameters.

### Usage flow

```
kg_schema()                              → discover valid types/relations
kg_help(domain="node")                   → learn node CRUD with examples
kg(graph="fridge", script="node find 'compressor'") → execute
```

## Resources

Static resources (fixed URIs):
- `kg://cwd` — current working directory
- `kg://graphs` — discovered graph files

Resource template (parameterized URI):
- `kg://graph/{name}` — graph stats summary for a given graph

## Prompts

- `kg_workflow_prompt` — template for planning safe multi-step edits (discover → mutate → verify)
- `kg_collaborative_prompt` — collaborative graph improvement session: analyzes gaps and works with the user to fill them
- `kg_feedback_retrospective_prompt` — retrospective session using feedback signals + quality gaps to improve the graph

Ready-to-copy ingestion prompt: [`docs/ai-prompt-graph-from-docs.md`](ai-prompt-graph-from-docs.md)

## Common issues

- Tools not visible in client: verify command path and restart the client process.
- Feedback-required flow in some operations: follow `structured_content.requires_feedback` in `kg` responses and submit feedback via `uid=...` lines in the next `kg` script call (see `kg_help domain="feedback"`).
- Unexpected graph format behavior: check whether runtime is using default `.kg` mode or `--legacy` JSON mode.

See also: [`docs/troubleshooting.md`](troubleshooting.md)
