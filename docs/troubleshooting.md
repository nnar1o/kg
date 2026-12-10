# Troubleshooting

This page covers the most common issues reported by new users.

## I do not know which command shape to use

Use the explicit pattern first:

```sh
kg graph <graph-name> <command> ...
```

Example:

```sh
kg graph fridge node find cooling
```

Some shorthand commands still work (`kg fridge ...`), but the `kg graph ...` form is clearer and easier to teach.

## `cargo run` says it cannot determine which binary to run

This project exposes multiple binaries. Choose one explicitly:

```sh
cargo run --bin kg -- --help
cargo run --bin kg-mcp -- --help
```

## I cannot find my graph file after migration

Default runtime prefers `.kg`. If you started with `.json`, the original stays
readable and is converted to a side-by-side `.kg` only on the next successful
explicit mutation; reads never create or rewrite it.

Check both files:

```sh
ls *.json *.kg
```

If you need old behavior temporarily:

```sh
kg graph <graph-name> --legacy stats
```

## Why are `.kgindex` and `.kglog` files appearing?

They are sidecar files for `.kg` graphs:

- `.kgindex` - line index to speed up lookups
- `.kglog` - access and parser-warning log used by diagnostics (never a ranking input)

They are expected and managed automatically.

Both sidecars are versioned and carry a fingerprint of the graph bytes they
were built from. A successful mutation republishes them; reads never rewrite
them. A stale, mismatching, corrupt or older-version sidecar is ignored, and a
read falls back to a linear lookup or an in-memory index. Deleting a sidecar is
always safe.

## A write says the graph is locked

Writers serialize on an OS-held lock in `.kg/cache/<graph>.<ext>.<hash>.write.lock`.
The lock is released by the operating system when the process exits, so a
killed writer never leaves a stale lock and the lock file itself is not
deleted (deleting it would let two writers own different inodes).

If another process legitimately holds the lock, the write fails with:

```
graph is locked by another process: <path> (waited N ms)
```

Wait for the other writer, or raise the wait budget:

```sh
KG_GRAPH_LOCK_TIMEOUT_MS=60000 kg graph <graph-name> node add ...
```

The default is 30 seconds. A lock file left on disk is normal; only its
in-process OS lock means anything.

## What happens when the graph path is a symlink?

An existing symlink resolves once to its target for load, lock, save, backup
and cache identity. A write through the alias updates the target and leaves the
symlink itself intact. A dangling symlink is rejected instead of being treated
as a new graph. Hard-link aliases are refused on platforms that expose link
counts; independent hard-linked "graphs" are not a supported write identity.

## A write reports "committed but ..."

The graph replace (JSON/`.kg`) or the redb transaction is the commit point.
Everything after it — backup rotation, search index, event log — is derived
data:

- `graph <path> committed but the search index was not updated` — the graph
  change is saved; the next search rebuilds the index from current content.
- `graph <path> committed but the event log entry was not written` — history
  is incomplete for that action, but the graph is current.
- `graph <path> committed but directory sync failed; durability is uncertain`
  — the data was renamed into place but the directory entry may not survive a
  power loss. Re-running the mutation is safe only if it was not reported as
  failed; never retry a command that reported a committed-with-warning result.
- `graph <path> committed but the previous backup could not be written` — the
  rotating `.bak` copy failed; the graph itself is saved.

Failures *before* the commit point keep the previous graph readable and are
reported as normal errors.

## What are the durability limits per platform?

The primary write is a synced temp file followed by an atomic rename, then a
best-effort sync of the containing directory. On Unix the directory is fsynced,
so a committed write is durable across a power loss once the command reports
success. On Windows `std` cannot fsync a directory handle; the file contents are
synced before the rename, but the directory entry itself has a weaker guarantee.
Specialized filesystems that do not honor file or directory sync inherit their
own limits. A `dir_sync` fault or a platform that rejects directory sync reports
`durability_uncertain` instead of claiming rollback.

## A custom schema blocks a write

`.kg.schema.toml` is discovered from the current directory upwards. A schema
that exists but cannot be read or parsed now fails the write instead of being
silently ignored, and the error names the schema path. A schema that is simply
absent is fine; built-in checks still run.

Writes validate the final candidate graph before persisting it, so uniqueness
constraints, allowed relations, required fields and dangling edge references
are rejected with no partial write. Reads of existing graphs continue to work,
and a broken schema never makes a graph unreadable.

The advisory report from `kg graph <name> check` (edge type-rule lint, quality
warnings and orphan notes) stays advisory: it describes existing data rather
than a broken candidate and does not block writes.

To test the recovery paths deterministically, `KG_FAULT_INJECT` accepts
`pre_commit`, `post_commit`, `index_write`, `backup`, `dir_sync`, `event_log`
and `schema_read`. It is a diagnostic hook for tests, not for normal use.

## `kg` reports a failed migration

Before a legacy `.json` graph is converted, `kg` writes a required, synced
backup of the exact source snapshot to
`.kg/cache/<graph>.json.pre-migration.bak`. If that backup cannot be written
the mutation is refused and the source graph stays untouched. The mutation
validates the normalized candidate, holds the source and target writer locks,
rechecks that no other writer published a `.kg` in the meantime, and only then
publishes the target. The original JSON is retained.

The BM25 index sidecar (`.kg/cache/<graph>.index.db`) follows the same rule:
it stores its format version, the exact source fingerprint, the indexed-content
fingerprint, the effective normalization fingerprint and the build identity.
An index is reused only for the snapshot and build that created it; missing,
stale, corrupt, mismatching or older-format indexes are ignored and evaluated
in memory. A save whose indexed fields did not change refreshes only the source
fingerprint and reuses the token body verbatim.

## Why is a `<graph>.index.db` file in `.kg/cache`?

It is the derived BM25 index used by `--mode bm25` and `--mode hybrid` on the
redb backend:

- it stores interned document tokens plus the exact source, indexed-content,
  normalization and build identities
- a save reuses the token body when the indexed content (ids, names,
  descriptions, aliases, facts and notes) and build inputs did not change; a
  metadata-only save refreshes only the source fingerprint
- a different `KG_SCORE_SYNONYMS` map, another build/version, or a graph
  snapshot mismatch is a cache miss, never primary corruption
- a stale, corrupt or older-format file is ignored and rebuilt in memory, so it
  is always safe to delete
- `find` still replays the same scoring for persisted and freshly built indexes,
  so results and ordering do not depend on the cache


## `node get` / `node find` returns nothing

Check these in order:

```sh
kg list --full
kg graph <graph-name> node find <query> --limit 20
kg graph <graph-name> node find <query> --full
```

Common causes:

- wrong graph name
- wrong node ID prefix (for example `concept:` vs `process:`)
- searching by term not present in `name/description/facts/aliases`

## Validation says my graph is invalid

Run:

```sh
kg graph <graph-name> check --errors-only
```

Typical fixes:

- missing required node fields (`type`, `name`)
- unsupported relation for a source/target type pair
- `importance` outside `0.0..=1.0`

For stricter format checks:

```sh
KG_STRICT_FORMAT=1 kg graph <graph-name> check
```

## MCP server starts but client does not show tools

Verify the configured command path is absolute and executable:

```sh
command -v kg-mcp
ls -l /absolute/path/to/kg-mcp
```

Minimal config pattern:

```json
{
  "mcpServers": {
    "kg": {
      "command": "/absolute/path/to/kg-mcp"
    }
  }
}
```

Also confirm the configured binary runs from a terminal with an MCP
initialize request. The `initialize` response's `serverInfo.version` is the
version that is actually running; do not assume it matches the repository
checkout or the `kg` CLI version. Then request `tools/list` and expect exactly
six tools: `kg`, `kg_find`, `kg_get`, `kg_help`, `kg_node_add`, `kg_schema`.
If an old name such as `kg_command` appears, the client is talking to an old
binary or showing a cached registry.

After upgrading `kg-mcp`, restart the MCP client process. Many clients cache the
tool list and startup configuration for the lifetime of the client, so a
running client can keep the previous binary and old tools until restarted.
Check that the client config points at the intended absolute path, not a
shadowed executable from `PATH`.

The client may show a JSON-RPC or MCP error when the server exits during
startup; run the same command manually and read stderr, which is kept separate
from MCP stdout.

## Import commands fail

First check command-specific help:

```sh
kg graph <graph-name> import-csv --help
kg graph <graph-name> import-md --help
```

Then validate input format against:

- [`docs/import-csv.md`](import-csv.md)
- [`docs/import-markdown.md`](import-markdown.md)

## Release verification or installation fails

Run the local release checks:

```sh
cargo test --test agent_workflows
cargo test --test release_gate
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
```

- If the quality gate fails, check that
  `tests/fixtures/agent-workflows/golden.json` exists, has at least three
  positive cases, and that expected IDs were not silently changed.
- If an installer download fails the checksum check, do not run the binary;
  download the release `checksums.txt` again and verify manually.
- If a write reports a lock timeout, another process still holds the OS lock on
  `.kg/cache/<graph>.<ext>.<hash>.write.lock`. Stop that writer; a lock file
  left behind by a killed writer does not block anything and is reused as-is.
- If a `.kg` file is rejected, re-run with `KG_STRICT_FORMAT=1` to force strict
  parsing; the failed read does not rewrite the source file.

The full release and rollback procedure is in
[`docs/release-verification.md`](release-verification.md).

## Still stuck?

Collect these outputs before reporting an issue:

```sh
kg --version
kg list --full
kg graph <graph-name> check --limit 100
```

This usually makes support much faster.
