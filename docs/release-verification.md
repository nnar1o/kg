# Release verification

This runbook defines the offline evidence required before a `kg` release is
declared ready. CI never publishes a release; only the tagged `Release`
workflow publishes artifacts.

## Offline acceptance suite

`tests/agent_workflows.rs` starts real `kg` CLI processes and real `kg-mcp`
children over stdio in isolated temporary workspaces. It covers:

1. bootstrap, graph creation, schema/help, nodes, edges, notes, KQL,
   validation and export/import reopen;
2. two-graph isolation, explicit `graph` scope, `use` overrides and failed
   operations that must not touch either graph;
3. mixed success/failure scripts in `best_effort` and `strict` modes,
   including committed partial work and structured step errors;
4. legacy schema-1 JSON with retired feedback metadata, generated records,
   fail-closed invalid `.kg` input, stale cache rebuild and a leftover writer
   lock file that no longer blocks the next write;
5. read-only quality review, explicit edit, re-review with unrelated findings
   intact, and deterministic golden retrieval metrics;
6. the documented CLI/MCP quickstart contract and the three-tool MCP surface.

No scenario uses a network service, live model, real `$HOME`, or project graph.
All fixtures live under `tests/fixtures/agent-workflows/`.

## Quality gate

`tests/release_gate.rs` runs the production `kg baseline` command against
`tests/fixtures/agent-workflows/golden.json` and
`quality-graph.json`. It fails when:

- the golden fixture is missing or unreadable;
- the fixture evaluates zero cases or fewer than 3 cases;
- fewer than 3 positive cases are retrieved;
- `hit_rate`, `top1_rate`, `MRR` or `nDCG@k` differ from the recorded exact
  value (`1.0` for the current fixture);
- the fixture graph no longer has the expected 4 nodes, 2 missing
  descriptions and 2 missing facts.

Never edit expected IDs just to make this gate pass. A deliberate expectation
change needs a rationale in the release record.

## Commands

Run from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo bench --no-run
cargo bench --bench large_graph -- --quick
```

Validate the OpenSpec change when the CLI is installed (record the version):

```sh
openspec --version
openspec validate verify-agent-workflows --strict
```

If `openspec` is unavailable, record it as unverified rather than passing it.
The planning review used OpenSpec CLI 2.2.0.

## CI matrix

`.github/workflows/ci.yml` runs:

- `cargo test` on Ubuntu, macOS and Windows (tests only; the representative
  benchmark runs once on Ubuntu to avoid redundant execution);
- strict Clippy (`-D warnings`) and the formatting check on Ubuntu;
- benchmark compile plus a representative quick benchmark on Ubuntu, with
  `benchmark-results.txt` and `benchmark-metadata.txt` uploaded.

Benchmark metadata records the commit, Rust version, host, graph sizes, seed
(the generator is deterministic; there is no RNG) and the exact command.
Timing assertions are not part of the test suite. A candidate with more than
20% median regression on an unchanged workflow must be compared on the same
host and explicitly reviewed before merge.

CI platform statuses must be recorded from actual runs. A platform that was
not run is `unverified`, not `passed`.

## Supported release targets

The release workflow builds and verifies:

| OS | Target |
| --- | --- |
| Linux x86_64 | `x86_64-unknown-linux-gnu` |
| macOS Intel | `x86_64-apple-darwin` |
| macOS Apple Silicon | `aarch64-apple-darwin` |

No Windows release artifact is produced. Windows is covered by the CI test
matrix only. `install.sh` refuses unsupported OS/architecture pairs.

## Release prerequisites

1. The working tree is clean and CI is green for the release commit.
2. `CHANGELOG.md` has the intended Unreleased entry moved into the version
   section and the version is bumped in `Cargo.toml`, `server.json`, and
   `RELEASE.md` as applicable.
3. Local acceptance, quality gate, strict lint, format and benchmark compile
   pass.
4. The OpenSpec change is validated and archived only after verification.
5. Backup user graphs before upgrading:

   ```sh
   cp -a ~/.kg ~/.kg.backup-$(date +%Y%m%d-%H%M%S)
   ```

6. Create and push the tag separately from CI:

   ```sh
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

The tagged workflow builds, stages `kg`, `kg-mcp`, `kg-tui`, writes
`checksums.txt` with asset-relative names, and publishes only then.

## Artifact verification

```sh
sha256sum -c checksums.txt     # Linux
shasum -a 256 -c checksums.txt # macOS
```

`install.sh` downloads `checksums.txt` first and refuses to install a binary
whose checksum is missing or does not match.

## Migration, recovery and rollback

- Legacy `.json` and schema-1 `.kg` graphs remain readable without rewriting
  the primary file. The first successful explicit mutation creates a
  side-by-side `.kg` and a `.migration.log`; keep the original JSON until the
  new file has been reviewed. Reads never migrate.
- Invalid `.kg` input fails closed under `KG_STRICT_FORMAT=1`; mutation parsing
  rejects structurally lost entries before any write. The source graph is not
  rewritten by a failed read or mutation.
- A stale `.kgindex` is ignored by reads and republished by the next successful
  mutation. A corrupt index can be deleted safely; it is derived data.
- A writer that crashes may leave
  `.kg/cache/<name>.<ext>.<hash>.write.lock` on disk. The kernel releases the
  OS-held lock when the writer dies, so the leftover file is inert and the next
  write reuses it; `KG_GRAPH_LOCK_TIMEOUT_MS` only bounds waiting on a live
  holder. Never delete the lock file while a writer is running.
- To roll back an upgrade: stop clients, restore the backup directory or the
  previous binary, and remove only derived caches (`*.kgindex`, `*.kglog`) if
  they are suspect. Never delete the primary `.kg`/`.json` graph to recover a
  cache problem.
- Primary graph writes go through the graph store and the writer lock. Review
  operations do not mutate graph bytes.

## Evidence record

Record this in the release or change report:

```text
commit:
date:
hosts actually tested:
cargo fmt:
cargo clippy:
cargo test --all-targets:
cargo test --test agent_workflows:
cargo test --test release_gate:
cargo bench --no-run:
cargo +1.89 check --locked --all-targets (MSRV):
representative bench + metadata:
openspec validate (version):
CI run URL and per-platform status:
known limitations / unverified items:
```

Known limits for this change: the acceptance review workflow uses the real
`quality review --as-of <RFC3339 UTC> --limit <N> --json` command (CLI and
MCP) with a fixed snapshot date. The goldens use the current baseline metric code.
Do not claim historical platform logs were verified.
