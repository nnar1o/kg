# kg - local knowledge graph for your AI assistants

<img width="434" height="369" alt="image" src="https://github.com/user-attachments/assets/f53bf36f-ac6e-4f83-afaf-00ea9ef12b7e" />

![CI](https://img.shields.io/github/actions/workflow/status/nnar1o/kg/ci.yml?branch=master)
![Release](https://img.shields.io/github/v/release/nnar1o/kg?display_name=tag&sort=semver)
![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg)

> **Beta** - APIs may still change and some bugs are still expected.


`kg` gives your AI assistant persistent, structured, editable project memory stored locally as a knowledge graph.

Instead of relying only on document chunk retrieval, you can keep architecture, decisions, incidents, rules, dependencies, and workflows in a graph that is readable, reviewable, and Git-friendly.

Use it when you want your assistant to understand an existing project across sessions — not start from zero every time.

## Why use it

- **Persistent memory** — keep project knowledge between conversations
- **Structured, not fuzzy** — inspect nodes, edges, facts, and gaps directly
- **Editable and reviewable** — store graphs as `*.kg` files with readable diffs
- **Local-first** — your project memory stays on your machine in git-friendly format
- **Works with MCP clients** — connect it as a local stdio MCP server

## Why not just RAG

Classic RAG is good for retrieving text chunks from documents.

`kg-mcp` is better when you want:
- stable project memory instead of repeated retrieval
- explicit facts, relations, and dependencies
- graph updates during real work with the assistant
- something you can inspect, version, diff, and improve over time

## Installation

Requires Rust 1.89 or newer (the declared minimum supported version; see
`rust-version` in `Cargo.toml`).

### From crates.io

```sh
cargo install kg-cli
```

### From script

Recommended install:

```sh
curl -sSL https://raw.githubusercontent.com/nnar1o/kg/master/install.sh | sh
```

You can also download a ready binary from GitHub Releases.

## Connect `kg-mcp` to Your AI Client

Add `kg-mcp` as a local stdio MCP server.

Example config:

```json
{
  "mcpServers": {
    "kg": {
      "command": "/absolute/path/to/kg-mcp"
    }
  }
}
```

After that:

1. restart your AI client,
2. confirm the `kg` MCP server is available,
3. start using the prompts below.

Optionally, give the server one immutable default graph for graphless
requests — resolved once at startup as `--graph NAME` >
`KG_DEFAULT_GRAPH=NAME` > `default_graph` in the nearest `.kg.toml` to the
server's startup directory (for example `default_graph = "host"` in
`$HOME/.kg.toml`, shadowed by a project `.kg.toml`):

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

Explicit `graph`/`use`/canonical selection always overrides the default, the
default also applies to graphless writes, and changing it requires an MCP
restart. Without any configuration, graph-scoped commands still require an
explicit selection (`graph_required`). Full details and limits:
[`docs/mcp.md`](docs/mcp.md)

For a task with plausible prior knowledge, start with a typed read rather than
schema discovery:

```text
kg_find(query: "login timeout", graph: "project")
kg_get(id: "bug:login_timeout", graph: "project")
```

For project/host/general routing, the retry bound, current-source verification
and the explicit durable-write rule, copy
[`docs/agents-kg-template.md`](docs/agents-kg-template.md) into your global and
project agent instructions.

Full MCP setup and reference: [`docs/mcp.md`](docs/mcp.md)

## SCL quickstart

`kg` understands short, verb-first English commands (SCL — Simple Command Language).
The active graph is resolved from your config automatically.

```text
find "compressor defrost"
get concept:refrigerator
add concept:smart_fridge --name "Smart Fridge" --description "Connected refrigerator"
modify concept:smart_fridge --importance 0.9
remove concept:old_idea
connect process:compressor_control TRIGGERS process:auto_defrost
disconnect process:compressor_control TRIGGERS process:auto_defrost
list nodes
stats
use fridge
help
```

### Core verbs

| Verb | What it does |
|------|-------------|
| `find <query>` | search nodes by text |
| `get <id>` | fetch one node by id |
| `add <id> --name "Name"` | create a node (type inferred from id prefix) |
| `modify <id> --field value` | update node fields |
| `remove <id>` | delete a node |
| `connect <src> <REL> <dst>` | create an edge (alias: `add edge`) |
| `disconnect <src> <REL> <dst>` | delete an edge (alias: `remove edge`) |
| `list nodes\|edges\|types\|relations\|graphs` | list graph contents |
| `stats` | show graph statistics |
| `use <graph>` | switch active graph |
| `help [verb]` | get help for a verb or all |
| `strict` | disable defaults for following lines |

### IDs

Format: `<type>:snake_case` — e.g. `concept:fridge`, `bug:door_seal`, `process:compressor_cycle`.

### Relations

`HAS USES STORED_IN TRIGGERS CREATED_BY AFFECTED_BY AVAILABLE_IN DOCUMENTED_IN DEPENDS_ON TRANSITIONS DECIDED_BY GOVERNED_BY READS_FROM`

### Tips

- Flags go after positional args. Quote multiword values.
- Separate commands with `;` or newlines. Lines starting with `#` are comments.
- Use `use <graph>` to switch graphs within a script.
- Canonical `kg <graph> node find ...` commands still work as fallback.
- Full SCL reference: [`docs/scl.md`](docs/scl.md)

## Generate a Graph

This is the first workflow for a new project: ask the assistant to create or extend a graph from your documentation.

By default, graphs are stored in `~/.kg/graphs` as `*.kg` files.

Minimal prompt:

```text
You are connected to kg-mcp.

Project graph name: payments

Build or extend this graph from the project documentation I provide.
Use `payments` as the graph name for all graph operations.

Only add facts grounded in source material.
If an important fact is missing and can be inferred safely from the provided docs, update the graph.
If something is ambiguous, ask or record it as a note instead of inventing facts.
```

Example prompt with documents:

```text
Use kg-mcp to build or extend the `payments` graph from these documents:
- docs/payments/overview.md
- docs/payments/retries.md
- docs/payments/providers.md

Only add facts grounded in the documents.
If something is ambiguous, keep it out of the graph or record it as a note.
When you finish, summarize what was added, what remains unclear, and what document should be ingested next.
```

Longer prompt for this workflow: [`docs/ai-prompt-graph-from-docs.md`](docs/ai-prompt-graph-from-docs.md)

For a ready-made repository example, run `cargo run --bin repo-example` to generate `repo-example.kg` from this repo.

### Explicit imports

`kg` never crawls a directory, extracts code symbols, or generates document
sections. You decide what enters the graph and import it explicitly:

```sh
kg graph payments import-md --path docs/payments.md
kg graph payments import-csv --nodes nodes.csv
kg graph payments import-json --input graph.json
```

Source references such as `SOURCECODE src/graph.rs` or `DOC docs/manual.md` are
ordinary strings. They are stored and displayed, but they never cause the CLI to
read or index the referenced files. This keeps graphs portable and avoids
implicit filesystem work.

For a ready-made, manually authored example, run `cargo run --bin repo-example`
to generate `repo-example.kg` from this repository.

## Search modes and storage

`node find` is deterministic and supports explicit modes:

- `--mode fuzzy` — lexical/fuzzy matching over names, descriptions, aliases, facts and notes;
- `--mode bm25` — BM25 over the same indexed fields, with a reusable local index cache;
- `--mode hybrid` (default) — the configured BM25/fuzzy blend;
- `--mode vector --vector-query ...` — local vectors imported with `vectors import`.

Scores combine lexical relevance with explicit `importance` and an authority cap. No
usage history, feedback or learned state changes the result order.

Graphs are stored under `~/.kg/graphs` (or `graph_dir`/`graph_dirs`) as native `.kg`
text by default. `backend = "redb"` stores the same graph JSON in a `.db` file.
Legacy `.json` graphs remain readable; an explicit write migrates them side-by-side to
`.kg` after writing a backup, and `.kg` files with legacy generated records keep those
records as static data.

## Ask the Assistant About Facts in the Graph

Once the graph exists, the normal workflow is to ask the assistant to inspect it and answer questions from it.

Example prompt:

```text
Use kg-mcp to inspect my existing `payments` graph.

I want to understand:
- how payment authorization works,
- what triggers retries,
- which external providers are involved,
- which datastore reads and writes are part of the flow.

If the graph is missing critical information, say exactly what is missing.
```

Other useful questions:

- "What rules control retries in the `payments` graph?"
- "Which systems write to the orders datastore?"
- "What is missing or weak in this graph?"
- "Which nodes and edges explain the authorization flow?"

## Add or Update Facts Through the Assistant

You can also ask the assistant to improve the graph while you work.

Example prompt:

```text
Use kg-mcp to review my existing `payments` graph.

Find:
- missing important nodes,
- weak descriptions,
- missing facts,
- suspicious or low-value edges.

Apply safe improvements where possible.
Only add facts grounded in the graph, the provided docs, or the current discussion.
If something is ambiguous, leave it out or add a note.

When you finish, summarize:
- what was wrong,
- what you changed,
- what still needs manual review.
```

This works best when your main system prompt or project prompt already tells the assistant which graph belongs to the project.

Minimal project-level prompt:

```text
You are connected to kg-mcp.
For this repository the project graph is `payments`; query it first with
kg_find (exact ID or 2-5 keywords, limit 5) before investigating a relevant
bug, feature or architecture task. Use kg_get only for useful IDs.
The graph is historical context: verify current source, configuration and
tests before treating it as fact.
If a search has no match, continue without KG; do not retry identical calls
or request schema/help as a routine prerequisite.
After significant work, save verified durable facts in `payments` with
kg_node_add (new node) or kg node modify / note add (existing node), after
checking for a duplicate ID. Never save raw chat, secrets or guesses.
```

The full project/global block, explicit graph examples and delegated
review/subagent template are in
[`docs/agents-kg-template.md`](docs/agents-kg-template.md).

## Tips

### Project config (`.kg.toml`)

`kg` looks for `.kg.toml` in the current directory and its parent directories.

Example:

```toml
backend = "json" # json backend writes native .kg files by default
graph_dir = ".kg/graphs"
graph_dirs = ["../shared-graphs", "../team-graphs"]
user_short_uid = "dev_01"
default_graph = "payments" # MCP instance default when the nearest .kg.toml is consulted

[graphs]
payments = "graphs/payments.kg"
```

Notes:

- `backend = "json"` is the default and prefers `.kg` text graphs.
- `backend = "redb"` stores graphs in `.db` files.
- `graph_dir` sets a primary graph directory.
- `graph_dirs` adds extra directories searched by `kg list` and graph resolution.
- `default_graph` is only the MCP server instance default (lowest priority:
  `--graph` and `KG_DEFAULT_GRAPH` win; see [`docs/mcp.md`](docs/mcp.md)).

### Keep Graphs in Git

The default graph directory is `~/.kg/graphs`.

You can put that directory under git.

Recommended approach:

- keep the main `*.kg` graph files in git,
- ignore generated sidecars and local operational files,
- treat backup snapshots and event logs as local machine history unless you explicitly want to version them.

Suggested `.gitignore`:

```gitignore
*.kglog
*.kgindex
*.event.log
*.migration.log
*.bak
*.bck.*.gz
```

In practice:

- `*.kg` is the main graph file you usually want to review and commit,
- `*.kglog` is a local access log (hits and warnings),
- `*.kgindex` is a generated line-offset index, refreshed by mutations and ignored when stale,
- `*.event.log` is a local append-only change timeline,
- `*.bak` is the previous on-disk version from the last write,
- `*.bck.*.gz` are periodic compressed backup snapshots,
- `*.migration.log` is a migration report; legacy JSON becomes a side-by-side `.kg` on the first successful explicit mutation, never on a read.

The BM25 cache stores the exact source, indexed-content, normalization and build identities. It is reused only for the same loaded snapshot and effective configuration, and a metadata-only save reuses its token body unchanged.

`*.kg` is git-friendly and intentionally structured to make diffs readable and merges easier when several people work on the same graph.

### Export a Graph to HTML

To generate an interactive HTML view of a graph:

```sh
kg graph payments export-html --output payments.html
```

You can keep the generated HTML as a shareable visual snapshot of the current graph.

## Verify a Build

The repository ships offline acceptance tests that drive real `kg` and
`kg-mcp` processes in temporary workspaces, plus a deterministic retrieval
quality gate:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo bench --no-run
```

No test uses a live model, network service, or your real `~/.kg` graphs. See
[`docs/release-verification.md`](docs/release-verification.md) for the release
gate, checksum verification, backup/migration and rollback procedure.

## Interactive explorer

`kg-tui <graph>` opens a read-only terminal explorer (backend-aware search,
query groups, filters, score inspection, relation navigation). See
[`docs/tui.md`](docs/tui.md) for usage, keys, and freshness semantics.

## Documentation

- [`docs/tui.md`](docs/tui.md) - kg-tui explorer usage, keys, scores and freshness
- [`docs/mcp.md`](docs/mcp.md) - MCP setup and tool reference
- [`docs/ai-prompt-graph-from-docs.md`](docs/ai-prompt-graph-from-docs.md) - longer prompt for document ingestion
- [`docs/build-graph-from-docs.md`](docs/build-graph-from-docs.md) - graph-building workflow from docs
- [`docs/troubleshooting.md`](docs/troubleshooting.md) - common issues
- [`docs/release-verification.md`](docs/release-verification.md) - offline acceptance, quality gate and release runbook

## Contact

For questions or feedback: `nnar10@proton.me`
