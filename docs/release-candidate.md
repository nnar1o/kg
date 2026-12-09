# Release candidate record — kg 0.4.0 (proposed)

## Verdict: **NOT_READY**

Do not tag or publish. Required evidence is missing because prerequisite
sprints are not implemented (details under "Missing evidence"). This record
is the sprint-13 evidence artifact; no tag, GitHub release, or registry
publication was performed, and none will be without separate authorization.

| Field | Value |
| --- | --- |
| Proposed version | 0.4.0 (pre-1.0 breaking minor; **not** a 1.0 stability promise) |
| Date | 2026-12-09 |
| Branch | `change/prepare-stable-release` (worktree `kg-prepare-stable-release`) |
| Base commit | `3dffe19` feat(openspec): complete sprint 8 verification gates (8.1-8.7) |
| Code commit at first writing | `2d9e2af` (13.5) + tasks-heading fix for strict validation |
| Host | Darwin arm64 (macOS), rustc 1.97.1; Linux evidence: Docker `rust:1.89-bookworm`, Linux 7.0.14-linuxkit **aarch64** |
| OpenSpec CLI | 2.2.0 |

## Version and tag check (13.1)

- `git tag`: latest is `v0.3.0` (2026-08-05); **no `v0.4.0` tag or GitHub
  release exists** — 0.4.0 is free to use when authorized.
- Aligned to 0.4.0: `Cargo.toml`, `Cargo.lock` (kg-cli entry via cargo),
  `server.json`. `kg-mcp` reports `CARGO_PKG_VERSION`, so it follows
  automatically (verified: `kg --version` → `kg 0.4.0`).
- Added missing `rust-version = "1.89"` to `Cargo.toml` (README already
  claimed it; only `clippy.toml` declared MSRV before).
- `CHANGELOG.md`: former Unreleased section became `[0.4.0] - 2026-12-09`
  with breaking-change summary; historical `[0.3.0]` entry preserved.
  `RELEASE.md` gained a v0.4.0 section above the historical v0.3.0 notes.
- Breaking changes (see CHANGELOG for full text): filesystem scanner and
  feedback/adaptive ranking removed; typed CLI/MCP application boundary with
  `structuredContent` fields; annotate marker format changed; OS-held writer
  lock; MSRV 1.89. Legacy graphs stay readable; retired `scan*`/`feedback_*`
  fields are ignored on read and no longer written. **No downgrade
  compatibility is promised** for graphs written by 0.4.0.

## Local gates (13.6, run on candidate commits)

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass (exit 0) |
| `cargo clippy --locked --all-targets -- -D warnings` | pass |
| `cargo test --locked` (macOS arm64) | pass — 24 suites, 0 failed (1 ignored: `tests/persistence_hardening.rs:96`) |
| `cargo test --locked` (Linux container, rust 1.89) | pass — 24 suites, 0 failed |
| `cargo +1.89 check --locked --all-targets` (MSRV) | pass |
| `cargo bench --locked --no-run` | pass |
| `cargo build --release --bins --locked` | pass |
| `cargo test --locked --test release_gate --test retrieval_quality` | pass (5 + 10) |
| `cargo bench --bench large_graph -- --quick` | ran; see Performance |
| `openspec validate prepare-stable-release --strict` | **valid** (after unnumbering task groups, matching archived style) |
| `openspec validate --all --strict` | 8 passed, **4 failed** — the other active changes (`fix-data-integrity`, `optimize-retrieval-performance`, `evaluate-agent-memory-quality`, `modernize-knowledge-explorer`) fail strict in their own branches |

Windows test matrix: **exact-candidate CI FAILED** (pre-existing; see CI
section). Local macOS and Linux-container runs are green.

## Performance (current-state measurement only)

`cargo bench --bench large_graph -- --quick` on this Mac (20000-node graph):
`find_bm25_with_index` ≈ 1.05 s, `find_bm25_cache_miss` ≈ 1.16 s,
`render_find_adaptive` ≈ 0.91 s. Sprint-10 measured-speedup and sprint-11
frozen-corpus evidence **do not exist** (those sprints are unimplemented);
no sprint-10/11 target is claimed met.

## Retrieval quality

`tests/release_gate.rs` passes against the golden fixture (hit/top1/MRR/nDCG
recorded exact `1.0`). The sprint-11 frozen ranked/explicit corpora and
context-size gate are absent; this gate is the sprint-6/8 fixture only.

## Artifacts and checksums (13.3)

Built locally from candidate source and staged asset-relative (mirroring
`.github/workflows/release.yml`): macOS aarch64 (native) and macOS x86_64
(cross). `shasum -a 256 -c checksums.txt`: all 6 assets OK.

```text
c656b34df2b176082d9a5f5c9fe5defc339db4a7b15d055fa05e401e3bbeab84  kg-aarch64-apple-darwin
03e010624c0b0e98879b72780de25b3de228fdb089f3d0196249273a329ed809  kg-mcp-aarch64-apple-darwin
9cc63dc5d3a2e094c46f78960aa6c02c344e87c21426bdc8296c5f6d36d712f8  kg-tui-aarch64-apple-darwin
f4e5694a14ed1711381fa60915ad426a413aa9bead4c07903b62309c0c3a8454  kg-x86_64-apple-darwin
f0cf42af5a6b37a832fdbe5dd15ab5e7fc2587f51d62857bb9214a6d9426f6b7  kg-mcp-x86_64-apple-darwin
7e3eff327f0e840df193aa22d7b67e8dfc680476eb688f5f702a10cc47d35083  kg-tui-x86_64-apple-darwin
```

Linux x86_64 artifacts were **not** built locally (no Linux x86_64
toolchain; Docker daemon only offers aarch64 here). They must come from the
tagged Release workflow on `ubuntu-latest` — after authorization.

Installer drill (temp HOME, curl shim serving staged assets, real
`install.sh`): happy path installs all three binaries and installed
`kg --version` → `kg 0.4.0`; missing checksum entry rejects (sentinel
preserved); corrupted asset rejects with `checksum mismatch`; missing
`checksums.txt` refuses; SIGINT during download preserves all previous
binaries — the last required fixing `install.sh` to two-phase
(download+verify all, then move all), committed in 13.3.

Workflow audit: `release.yml` and `publish-mcp.yml` trigger on `push.tags:
v*` only (no PR/branch publication); publish sets `server.json` version
from the tag; `ci.yml` is tests/lint/bench only and never publishes.

## Migration, backup, rollback drill (13.4)

Real v0.3.0 binary built from tag `v0.3.0` (worktree), so rollback was
**executed**, not merely reviewed:

- Legacy JSON (`tests/fixtures/agent-workflows/legacy-fridge.json`) and
  legacy `.kg` (`repo-example.kg`) read by 0.4.0; original files
  byte-identical after reads (side-by-side `.kg` may be created).
- Semantic parity via `export-json` (retired `scan*`/`feedback_*` keys
  excluded): JSON nodes 4=4, edges 1=1; `.kg` nodes 17=17, edges 20=20,
  old binary vs candidate.
- Backup → candidate write (node add forces conversion) → restore:
  restored `legacy.json` sha256 identical to original; drill node absent.
- Rollback: v0.3.0 reads the restored graph; semantic graph equals the
  original. (Observed, not promised: v0.3.0 also reads a 0.4.0-written
  graph in this drill — no downgrade compatibility is claimed.)

## Real terminal TUI acceptance (13.5)

New `tests/tui_pty_smoke.py` drives the real `kg-tui` binary in a
pseudo-terminal against an isolated fixture graph (no TestBackend):
types a query, checks result + Detail pane (description, facts,
connections), mutates the graph externally, presses F5, quits with `q`,
verifies exit 0 and terminal restoration (leave-alternate-screen bytes,
termios canonical+echo).

Commands (Linux in `rust:1.89-bookworm` container, aarch64; macOS native
staged release binaries on host):

```sh
python3 tests/tui_pty_smoke.py --kg <kg> --tui <kg-tui> --transcript <path>
```

Result on **both** platforms: **7/9 checks pass, exit 1**.

- PASS: startup frame; real search result; detail description;
  detail connections; `q` exits 0; leave alternate screen; termios restored.
- FAIL (genuine, sprint-12 features absent in current TUI):
  "sprint12: real score displayed" — current TUI shows `id | name`, no score.
  "sprint12: F5 reload shows external node" — graph is loaded once at
  startup; external writes never appear (no F5 handler).

Per `release-verification` spec ("missing real TUI evidence → NOT_READY"
and mandatory Linux PTY acceptance including score inspection and reload),
these failures alone force NOT_READY. Sprint-12 latency/counter evidence
(event-to-frame p50/p95, group/evidence counters) does not exist.

## Missing evidence (blockers to READY_FOR_TAG)

1. **Sprint 12 (`modernize-knowledge-explorer`) unimplemented**: no score
   display, no F5/reload, no lazy explanations, no latency/counter
   evidence, no `docs/tui.md`, no sprint-12 Linux PTY CI job. PTY smoke
   core passes; sprint-12 assertions fail (above).
2. **Sprint 7 (`fix-data-integrity`) unimplemented**: change still active
   with 0/12 tasks at baseline; its lossless-migration evidence is not
   available to this candidate (the 13.4 drill covers representative
   legacy files only, not sprint-7's full field-loss claims).
3. **Sprint 10 (`optimize-retrieval-performance`) unimplemented**: no
   measured-speedup evidence, no reusable snapshot-session evidence.
4. **Sprint 11 (`evaluate-agent-memory-quality`) unimplemented**: no frozen
   ranked/explicit corpora or context-size gate beyond the sprint-6/8
   golden fixture.
5. **`openspec validate --all --strict` not green**: 4 other active
   changes fail strict validation in their own branches (same
   task-group numbering pattern this change fixed locally).
6. **Exact-candidate GitHub CI**: run
   [48387925674](https://github.com/nnar1o/kg/actions/runs/48387925674) on
   commit `bf05e9c` (draft PR #9): MSRV ✓, clippy ✓, bench ✓, fmt ✓,
   Ubuntu tests ✓; **Windows tests ✗** — 3 pre-existing `agent_workflows`
   failures from backslash path mangling (`D:\a\kg\...` → `D:akgkg...`,
   os error 2); sprint-13 commits change no Rust code, so this is the
   known sprint-7 Windows defect, not a candidate regression. **macOS tests
   ✗-infra** — job never acquired a hosted runner ("not acquired by Runner
   of type hosted even after multiple attempts", 15m1s); no test code ran.
   A follow-up docs commit re-runs CI on the final HEAD; its run is linked
   from PR #9. CI status does not override blockers 1–5.
7. **Linux x86_64 release artifacts**: not built locally; require the
   tagged workflow (authorization-gated).

## Publication statement

No tag was created, nothing was published or uploaded, and no real user
install was performed. `READY_FOR_TAG` requires blockers 1–5 resolved on
their own branches, archived with evidence, then a fresh candidate run.
Stop here until the user authorizes the next step.
