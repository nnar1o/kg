# Sprint 8 (complete-verification-gates) evidence report

Recorded locally on this machine; no result below is based solely on archived
tasks.

## Gate results (this commit, after sprint-8 changes)

| Gate | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | pass |
| Lint | `cargo clippy --locked --all-targets -- -D warnings` | pass, no warnings |
| Tests | `cargo test --locked` | **490 passed, 0 failed, 1 ignored** |
| Acceptance | `cargo test --locked --test agent_workflows` | 11 passed (incl. rewritten quality-review workflow and new commit-failure workflow) |
| Persistence hardening | `cargo test --locked --test persistence_hardening` | 22 passed, 1 ignored |
| Release gate | `cargo test --locked --test release_gate` | 5 passed (incl. pipefail benchmark gate test and ci.yml contract test) |
| Retrieval quality | `cargo test --locked --test retrieval_quality` | 10 passed |
| Benchmark compile | `cargo bench --locked --no-run` | pass |
| MSRV | `cargo +1.89 check --locked --all-targets` | pass (rustc 1.89.0) |
| Windows compile | `cargo check --locked --all-targets --target x86_64-pc-windows-msvc` | pass |

Total test count across `cargo test --locked`: 490 passed (289 unit + 201
integration), 0 failed, 1 ignored (pre-existing ignored persistence helper).

## CI configuration (`.github/workflows/ci.yml`)

- Test matrix: ubuntu-latest, macos-latest, windows-latest with
  `fail-fast: false`; `cargo test --locked`.
- Lint: `cargo clippy --locked --all-targets -- -D warnings`.
- Format: `cargo fmt --all -- --check` (cargo fmt does not accept `--locked`).
- Bench: `cargo bench --locked --no-run`, then representative run under
  explicit `shell: bash` with `set -euo pipefail` piping to `tee`;
  metadata step records commit, ref, rustc, host, graph size, seed, command.
- MSRV job (Linux): installs Rust 1.89 and runs
  `cargo check --locked --all-targets`.

## Platform job URLs

Not yet available: this commit has not been pushed, so GitHub Actions has not
run for it. The exact matrix commands above were run locally instead,
including the Windows-target compile check that previously failed with E0433
on the two ungated symlink tests (now `#[cfg(unix)]` with portable coverage
kept on all platforms). Push the branch and record the run URLs here before
declaring the platform gate verified on GitHub.

## Benchmark status

- Compile: `cargo bench --locked --no-run` passes.
- Representative run: not executed locally in this session; the workflow runs
  it under `set -euo pipefail` so a failing benchmark can no longer pass
  silently through `tee` (covered by
  `benchmark_pipe_propagates_failure_under_pipefail`).

## OpenSpec

- CLI version: 2.2.0
- `openspec validate complete-verification-gates --strict`: **valid**
  (tasks.md restructured into group 8 so task numbering matches).
- `openspec validate --all --strict`: specs pass; the other five changes
  (sprints 7, 10, 11, 12, 13) still fail strict validation for the same
  sprint-numbering reason — pre-existing, out of sprint-8 scope.

## Known limitations

- GitHub CI job URLs pending (branch not pushed); local matrix equivalents
  above stand in until then.
- Benchmark numbers not recorded locally; only compile + failure-propagation
  gate verified.
- SCL `modify` has no `valid_to` option, so the expiry case sets validity via
  the CLI and asserts the finding through a real MCP review.
- `complete-typed-api` (sprint 9) was already implemented and archived
  (2026-12-09) before this sprint; its working-tree changes were checkpoint-
  committed unchanged so sprint-8 work starts from a clean tree.
