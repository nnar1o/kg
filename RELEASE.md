# Release and rollback runbook

The authoritative verification procedure lives in
[`docs/release-verification.md`](docs/release-verification.md). Before creating a
tag:

1. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`,
   `cargo test --all-targets`, `cargo bench --no-run` and the representative
   quick benchmark.
2. Confirm the quality gate and offline acceptance suite pass.
3. Back up `~/.kg` and record the exact commands and commit SHA in the release
   report.
4. Bump the version and move the Unreleased changelog entry in a separate
   commit; a tag never changes source.
5. Create and push the tag only after CI is green for that commit.

Artifacts are published only by the tagged `Release` workflow. It stages `kg`,
`kg-mcp` and `kg-tui`, writes asset-relative SHA-256 checksums, and the installer
refuses binaries whose checksum is missing or wrong. Supported targets are
`x86_64-unknown-linux-gnu`, `x86_64-apple-darwin` and
`aarch64-apple-darwin`; Windows is tested in CI but has no release artifact.

Rollback: stop clients, restore the previous binary and the backed-up `~/.kg`,
then remove only derived caches (`*.kgindex`, `*.kglog`) if they are suspect.
Never delete the primary graph to recover a cache problem. The writer lock is
OS-held and released when the writing process dies, so a lock file left behind
by a killed writer does not block the next write. Invalid graph input fails
closed under `KG_STRICT_FORMAT=1`.

---

# kg v0.4.1

First published release of the 0.4 line: identical breaking changes to the
never-tagged 0.4.0 preparation below (no scanner/feedback removal changes),
plus formatting/Clippy compliance with the current stable toolchain so CI is
green. See `CHANGELOG.md`.

---

# kg v0.4.0

Breaking release: removes the filesystem scanner and feedback/adaptive
ranking, unifies CLI and MCP behind one typed application boundary, and
requires Rust 1.89 or newer. Legacy graphs remain readable; retired fields
are ignored on read and no longer written. See `CHANGELOG.md` for the full
breaking-change list. Rollback: restore a backup with the previous binary;
downgrade compatibility for 0.4.0-written graphs is not promised.

---

# kg v0.3.0

Feature release: makes MCP graph scope explicit, tightens canonical/SCL script handling, and preserves feedback workflows.

## Highlights

- add the top-level MCP `graph` argument as the preferred graph selector
- persist `use <graph>` over later lines in the same script
- reject graph-scoped operations without `graph`, `use <graph>`, or an explicit canonical graph prefix instead of silently choosing a default
- improve canonical CLI/SCL grammar handling while preserving feedback-required and passive feedback behavior

## Installation

```sh
curl -sSL https://raw.githubusercontent.com/nnar1o/kg/master/install.sh | sh
```

## Previous: v0.2.24

# kg v0.2.24

Patch release: aligns MCP/SCL prompts and documentation with the current three-tool surface, correcting retrospective, importance, and provenance guidance.

## Highlights

- document the three-tool MCP/SCL surface: `kg`, `kg_help`, and `kg_schema`
- correct feedback-retrospective prompt commands and normalize importance guidance to `0.0..1.0`
- document generated-node provenance with `G`

## Installation

```sh
curl -sSL https://raw.githubusercontent.com/nnar1o/kg/master/install.sh | sh
```

## Previous: v0.2.23

# kg v0.2.23

Patch release: fixes `cargo fmt` formatting violations that caused CI failures in v0.2.22. No behavioral changes.

## Installation

```sh
curl -sSL https://raw.githubusercontent.com/nnar1o/kg/master/install.sh | sh
```

## Previous: v0.2.22

# kg v0.2.22

`kg_help` and the SCL cheat-sheet are now SCL-first: short verb-first commands are the primary syntax shown to LLMs, with canonical CLI as fallback.

## Highlights

- rewrite `scl_cheat_sheet()` with quick examples, core verbs, IDs, relations, and tips
- rewrite `get_help()` domain sections (node, edge, graph, feedback, batch, script) to lead with SCL syntax
- expand README SCL quickstart with a full verb table and practical examples

## Why this release matters

- LLMs using `kg-mcp` now see natural short-English commands first, reducing friction and canonical-CLI memorization
- help text is consistent with the SCL language the parser already accepts
- README onboarding matches the actual MCP tool surface

## Installation

```sh
curl -sSL https://raw.githubusercontent.com/nnar1o/kg/master/install.sh | sh
```

You can also download a release binary from GitHub Releases.

## Quick start

1. Add `kg-mcp` to your MCP client.
2. Restart the client.
3. Tell the assistant which graph belongs to the project.
4. Ask it to build or extend the graph from your docs.
5. Keep using the same graph in later conversations.

Minimal project prompt:

```text
You are connected to kg-mcp.
Project graph name: payments.
Use this graph for relevant reads and updates in this project.
If you notice important missing information that is grounded in the available docs or conversation context, update the graph as part of your work.
If uncertain, ask or add a note instead of inventing facts.
```
