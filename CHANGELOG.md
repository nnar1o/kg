# Changelog

## [Unreleased]

### Added
- Deterministic high-precision agent search profile (sprint 016): a shared
  `agent` match mode (exact canonical/legacy ID tier, then exact whole
  name/alias, then direct ALL across direct fields and attached notes; no
  ranked/neighbor fallback) available via `kg_find` (now the default, with
  Feature nodes included unless explicitly disabled; explicit `ranked` keeps
  the previous behavior), CLI `--match agent`, and the TUI match cycle. Agent
  hits carry a truthful `match_reason` (`exact_id`, `exact_name_or_alias`,
  `direct_all`) inside the existing byte budget. Frozen synthetic corpus
  (`tests/fixtures/agent-retrieval/`): hit@5=1.0, exact top1=1.0, zero
  negative hits, micro precision=1.0, MRR/nDCG=1.0; ranked output parity
  against the pre-tuning baseline is exact.
- Portable kg agent guidance (`docs/agents-kg-template.md`) with domain
  routing for configured project/host/general graphs, a typed-read-first
  workflow, a one-reformulation/one-correction retry bound, current-source
  verification and an explicit durable-write policy. The shipped skill,
  quickstart, server instructions, `kg init --target mcp` output, MCP workflow
  prompt and troubleshooting now follow the same rules; schema/help/stats are
  no longer presented as routine prerequisites, no-match searches are
  successful, and no automatic indexing or adaptive feedback is claimed.
- Bounded compact MCP responses (sprint 015): `kg`, `kg_help` and `kg_schema`
  default to `response_mode: "compact"` with documented complete-result
  budgets (4096 bytes for scripts, 2048 for help/schema; `budget_bytes`
  1024..=32768). Compact scripts omit redundant command/stdout echoes, cap
  typed read collections at 20 rows with accurate `total`/`returned`/`omitted`
  counts, and keep UTF-8-safe excerpts. Read-only results that cannot fit
  return an actionable `response_budget_too_small` result instead of claiming
  success; compact scripts also reject more than 64 non-comment steps before
  execution. `kg_help` returns a domain synopsis and `kg_schema` a summary or
  complete typed section. Mutation/export receipts, commit states, warning
  codes, errors and canonical changed IDs are never truncated; if mandatory
  receipts alone overflow, all are returned with `budget_exceeded: true`.
  Explicit `response_mode: "legacy"` preserves the previous shapes and detail
  and is the escape hatch for larger responses; it cannot be combined with
  `budget_bytes` or a schema `section`.
- Typed MCP reads `kg_find` and `kg_get` now take `budget_bytes`
  (512..=16384; defaults 1200 and 3000) and are bounded to the UTF-8 bytes of
  the complete compact JSON tool result, including the text mirror,
  `structuredContent` and `isError`. Packing is deterministic and preserves
  the ranked prefix: canonical ids, scores, counts, status and graph are never
  partially truncated, only names, descriptions, facts, aliases and note
  bodies are shortened at UTF-8 boundaries. Responses report `truncated`,
  `truncated_fields`, exact per-collection `omitted` counts and a
  `next_offset` that advances by exactly `returned`; a budget too small for
  the mandatory identity is a coded `response_budget_too_small` error rather
  than a non-advancing page. The text and `structuredContent` fields serialize
  the same compact DTO (no verbose duplicate), and the legacy `kg` script
  runner remains the explicit unbounded compatibility path. Byte budgets are
  not token counts. Measured on the fixed project-memory fixtures: typed
  compact result p50/p95/max 1138/1196/1198 bytes, full detail 1016/1070/1156
  bytes, conditional expected-id coverage 66/67 with hit@5 66/69.
- `kg-mcp` resolves a configured instance default graph once at startup
  (`--graph NAME` > `KG_DEFAULT_GRAPH` > nearest `.kg.toml` `default_graph`),
  so graphless SCL/canonical requests use it without repeating explicit
  selection. Explicit per-line, `use`, and top-level `graph` selection still
  outrank it per request, scope never leaks between requests, and global
  operations are unaffected. Blank/invalid supplied values and unreadable
  consulted configs fail startup on stderr instead of falling back.
  Compatibility: servers launched without `--graph`, the env var, or a config
  default behave exactly as before (`graph_required` without a selection);
  no graph format changes.
- MCP `kg_node_add` tool: create one node with typed, literal JSON fields
  (required `id`/`type`/`name`/`description`/`domain_area`/`provenance`/
  `sources`; optional `graph`, `confidence`, `importance`, `created_at`,
  `valid_from`/`valid_to`, `facts`, `aliases`). Shares the canonical CLI
  create path — same validation, locking and commit — with no script/shell
  parsing of field values, no upsert on duplicate ids (`conflict`), and
  actual commit state (`committed`/`not_committed`/`durability_uncertain`)
  in the typed receipt. An explicit `graph` never falls back; an omitted
  graph uses the server's configured default.
### Fixed
- Unified graph discovery across CLI `kg list`, SCL `list graphs` and the
  `kg://graphs` resource: one backend-aware read-only inventory advertises
  only readable graphs at the resolver-selected path (honoring configured
  aliases and native/legacy precedence), skipping `.git`/README/non-graph
  files, directories, dangling links and corrupt candidates with bounded
  `invalid_graph_candidate` diagnostics instead of advertising bogus stems
- `graph_required` recovery hints are now bounded to five complete names
  (serialized names array ≤ 256 UTF-8 bytes) with `available_total`/`omitted`
  counts and `discovery_unavailable` when inventory fails; missing explicit
  graphs still return `not_found` without falling back to a discovered graph

## [0.4.1] - 2026-12-10

First published release of the 0.4 line (0.4.0 was prepared but never tagged).
Same breaking changes as 0.4.0 below; this patch only brings the tree back to
green on the current stable toolchain.

### Fixed
- `cargo fmt --check` and strict Clippy (`-D warnings`) pass on current stable:
  reformat with current rustfmt and resolve `collapsible_if` /
  `field_reassign_with_default` in `tests/search_corpus.rs`

## [0.4.0] - 2026-12-09

Breaking pre-1.0 minor release. Removed the filesystem scanner and the
feedback/adaptive-ranking surface (see Removed below); legacy graphs stay
readable and retired fields are ignored on read. Requires Rust 1.89 or newer.
Release artifacts: Linux x86_64, macOS x86_64 and macOS aarch64 (Windows is
CI-tested only). No downgrade compatibility is promised for graphs written by
0.4.0; restore a verified backup with the previous binary to roll back.

### Added
- modernized `kg-tui`: backend-aware read-only loading (shared `SearchSession`,
  no migration/sidecar writes), Hybrid default matching the CLI, generation-safe
  paged search with per-group pages, filter/history modals, lazy score evidence,
  full scrollable detail with relation navigation, safe terminal lifecycle, and a
  required Linux real-binary PTY smoke (`tests/tui_pty_smoke.py`); see `docs/tui.md`
- add read-only `kg graph <graph> quality review --as-of <RFC3339 UTC>` with deterministic finding codes, evidence, suggested questions and bounded output, also available through the MCP `kg` script route
- expose a public embedding API for annotate and validation (`AnnotationCandidate`, `collect_annotations`, `render_annotated_text_with_graph`, `node_ref`, `validate_graph`, `ValidationReport`, `help_text`, `schema_text`)
- add fixed golden retrieval fixtures with fixture metadata, separate no-match checks and false-positive reporting to `kg baseline`
- offline end-to-end agent acceptance suite (`tests/agent_workflows.rs`) driving real CLI and stdio MCP processes in isolated workspaces
- deterministic golden retrieval quality gate (`tests/release_gate.rs`) that fails on missing, empty or unexpected fixtures
- release verification runbook with backup, migration, checksum and rollback steps

### Changed
- CLI and MCP now execute one typed application boundary (`ApplicationResult`,
  `ResultData`, stable `AppError` categories); `find`, `get`, `stats`,
  validation, graph list and node/edge/note writes expose typed data instead of
  MCP scraping rendered text
- MCP script execution lives in `kg::mcp` and shares SCL/canonical parsing and
  execution with the CLI; per-step `structuredContent` now carries `status`,
  typed `data`, `{code,message}` errors, commit status and warnings while
  retaining `cmd`/`kind`/`ok`/`stdout` compatibility fields
- MCP `strict` stops after the first failed step and returns that step as an
  error result; `best_effort` continues, and both preserve earlier commits
- render annotate matches as `text{{kg:<graph>|<node-ref>}}` typed markers instead of inline `[kg ... @...]` notes
- evaluate each `node find` query once and reuse the result for JSON, compact and full output plus access logging
- align BM25 retrieval to one deterministic implementation for persisted and in-memory indexes, with canonical-id tie-breaking and interned document tokens
- reuse the persisted BM25 index on save when the indexed content is unchanged; stale, corrupt or older-format caches fall back to a rebuild
- graph writes now serialize on an OS-held, per-graph lock that is released on process death; `KG_GRAPH_LOCK_TIMEOUT_MS` is unchanged
- graph saves are lossless for generated records: source references, confidence, importance, provenance, domain, validity dates and edge bidirectionality survive every save and export
- one canonical path identity is used for load, lock, save, backup and caches; writes through a supported symlink update the target without replacing the link, and dangling or hard-link aliases are refused
- reads are non-destructive: legacy JSON and `.kg` graphs are normalized in memory and migrate only on the next successful explicit mutation, with a required exact-snapshot backup and retained source JSON
- search indexes are bound to the exact loaded snapshot plus the effective normalization/build identity; metadata-only saves reuse the token body and a different `KG_SCORE_SYNONYMS` map never reuses another process's index
- storage returns typed `committed`/`durability_uncertain` outcomes with coded warnings for backup, directory-sync, index, event-log and migration-report failures
- custom schema discovery distinguishes a missing schema from an unreadable one, and explicit export/split destinations cannot overwrite an existing primary graph
- `kg` now requires Rust 1.89 or newer (declared `clippy.toml` MSRV); it uses the standard library's file locking instead of a hand-rolled lock file
- every mutation validates the final candidate graph (built-in structural checks plus the discovered `.kg.schema.toml`) before persisting through a single commit boundary
- malformed or unreadable custom schemas fail the write with the schema path instead of being ignored
- the graph replace or redb transaction is the commit point: backup, search-index and event-log failures after it are reported as warnings, not failed writes
- `GraphFile::load` no longer rewrites legacy graphs; conversion to the current format happens on the next write, under the writer lock
- CI now runs tests on Linux, macOS and Windows, strict Clippy, formatting, benchmark compilation and a representative benchmark with evidence upload
- installer verifies release checksums before installing binaries

### Removed
- filesystem/code indexing: `kg graph <graph> update`, the former `kg-index` scanner,
  Tree-sitter parsing, generated directory/file/document/section/symbol creation and
  `--scan` / `--scan_ignore_unknown` options
- feedback and adaptive ranking: `feedback-log`, `feedback-summary`,
  `--skip-feedback` / `--with-feedback`, MCP feedback lines and
  `requires_feedback`, feedback nudges, passive feedback, the retrospective
  prompt and feedback-based score boosts
- feedback/nudge configuration (`nudge`) and feedback fields from active graph
  models and CLI/MCP JSON output

### Migration
- Old graphs stay readable. Legacy generated records (`GDIR`, `GFIL`, `GDOC`,
  `GSEC`, `GSYM`, `GHAS`, `GDEF`, ...) are treated as static, manually editable
  data and keep their IDs, relations, notes and source strings.
- Retired `scan*`, `feedback_*` and `edge_feedback_*` fields are accepted and
  ignored when reading `.kg`, JSON or redb graphs, and are no longer written.
  Old `F` records in `*.kglog` are not replayed and never affect ranking.
- There is no automatic replacement for the scanner. Add knowledge with explicit
  `import-csv`, `import-md`, `import-json` or node/edge commands.
- The formerly implicit fallback is gone: removed commands and flags fail as
  unsupported instead of being silently executed or ignored.

### Fixed
- persist node `valid_from`/`valid_to` in the `.kg` format so temporal queries and review see declared node validity after JSON migration
- compute golden-set nDCG with the ideal count `min(k, unique expected ids)` instead of the number of returned rows, and reject empty expectations and invalid `k`
- a killed writer could leave a lock file that blocked every later write
- a redb sidecar-index failure could be reported as a failed mutation after the graph had already changed
- stale, corrupt or older-format BM25 and `.kgindex` caches are now detected by format version and content fingerprint and are ignored instead of serving stale results
- lazy `.json` to `.kg` migration writes a required backup first, runs under the target lock and never overwrites a concurrently created target
- `kg init --target mcp` now documents the actual three-tool MCP surface and explicit graph scoping

## [0.3.0] - 2026-08-05

### Added
- add explicit top-level MCP `graph` scope for graph-scoped scripts

### Changed
- persist `use <graph>` selection across later lines in the same MCP script
- improve canonical CLI and SCL grammar handling, including option and graph-prefix parsing
- preserve MCP feedback-required, buffered, and passive feedback behavior across the new scoping flow

### Fixed
- reject graph-scoped operations without an explicit `graph`, `use <graph>`, or canonical graph prefix instead of silently selecting a default graph

## [0.2.24] - 2026-08-02

### Fixed
- align MCP/SCL prompts and documentation with the three-tool surface (`kg`, `kg_help`, `kg_schema`)
- correct feedback-retrospective prompt commands and normalize importance guidance to `0.0..1.0`
- document generated-node provenance guidance with `G`

## [0.2.23] - 2026-07-24

### Fixed
- fix `cargo fmt` violations that broke CI fmt and test jobs in v0.2.22

## [0.2.22] - 2026-07-22

### Changed
- rewrite `kg_help` and SCL cheat-sheet to be SCL-first: short verb-first commands shown as primary syntax, canonical CLI shown as fallback
- expand README SCL quickstart with full verb table, examples, IDs, relations, and tips
- update `get_help` domain sections (node, edge, graph, feedback, batch, script) to lead with SCL examples

## [0.2.19] - 2026-06-26

### Changed
- reduce MCP tools from 22 to 3 (`kg`, `kg_help`, `kg_schema`)
- add `kg_help` tool with domain-specific documentation for common graph workflows
- update docs to reflect 3-tool MCP surface

## [0.2.18] - 2026-05-15

### Fixed
- fix adaptive non-full output behavior and expand regression coverage
- fix adaptive graph query test expectations

## [0.2.17] - 2026-05-10

### Added
- add scan controls for auto-indexed roots during graph resolution
- add generated ownership guards for indexed graph updates

## [0.2.16] - 2026-04-22

### Added
- add regression tests for generated node workflow (#6)

### Fixed
- restore `kg-mcp.rs` from v0.2.14 stable state to fix compilation errors
- fix `resolve_existing_node_id` and add unit tests for path parsing (#7)
- add `valid_from`/`valid_to` to MCP API for CLI parity
- fix API consistency improvements

## [0.2.15] - 2026-04-15

### Added
- support `graph_dirs = ["..."]` in `.kg.toml` to add extra graph directories scanned during graph resolution and `kg list`

### Changed
- clarify config docs in README: `backend = "json"` is the default `.kg` text-graph runtime, while `backend = "redb"` stores `.db` files

## [0.2.14] - 2026-04-14

### Fixed
- align `kg-mcp` `kg_node_add_batch` with single-node add schema behavior by applying schema validation before persist in batch mode
- normalize explicit `sources` in batch add to match single-add semantics and keep source references consistent
- make MCP feedback batch accounting treat graph update failures as failed items with clear error output
- return explicit `ERROR (...)` summaries with per-item failure lines for node/feedback batch outputs to avoid ambiguous `Error: OK (...)` client messages

## [0.2.13] - 2026-04-14

### Changed
- rebalance `node find` ranking to reduce hub/neighbor dominance by separating self-match and neighbor-context BM25 scoring with explicit weighting
- add IDF-aware lexical boost, proximity boost, and fact-volume normalization to improve relevance on large, dense graphs
- sort rendered link lists in compact/adaptive/full find outputs by query relevance when a query is present

### Fixed
- stabilize adaptive find/get rendering parity integration checks by normalizing link-line order in tests where query-relevance sorting is expected

## [0.2.12] - 2026-04-13

### Fixed
- exclude internal metadata nodes (`^:graph_info`) from `kg graph <graph> stats` output and counts
- make minimal `kg graph <graph> node add ...` workflow succeed by applying safe defaults for required metadata and sources

### Changed
- align create/check integration tests with canonicalized custom node IDs and persistent graph metadata node behavior
- add CLI smoke regression coverage for minimal `node add` defaults path

## [0.2.11] - 2026-04-11

### Added
- internal metadata node `^:graph_info` with persistent `graph_uuid=...`, auto-generated on graph load/save when missing
- `node find --include-metadata` flag to include metadata nodes in search results when explicitly requested

### Fixed
- deduplicate `node find` results using normalized node IDs to avoid duplicate hits from inconsistent ID casing/formatting
- align access-log counts with actual tuned `find` output by logging per-query result counts from tuned ranking path
- remove unintended `vector` weight influence from hybrid ranking denominator when vector scoring is not active
- reject `baseline --mode vector` explicitly instead of silently falling back to fuzzy behavior
- exclude metadata nodes (`^`) from `score-all` pairwise similarity generation

## [0.2.10] - 2026-04-11

### Added
- shared text normalization module used by both `score-all` and `node find`, including mandatory pure-number token removal, EN/PL stopword filtering, stemming, and synonym canonicalization
- `node find --mode hybrid` with weighted BM25 + fuzzy fusion and query rewrite/expansion
- optional `--tune bm25=...,fuzzy=...,vector=...` for controlling hybrid ranking weights

### Changed
- default `node find` mode is now `hybrid`
- score calculators use IDF-weighted overlap for description and attribute bundle components
- `score-all` cache metadata now marks normalization version (`normalization=v2`)

## [0.2.9] - 2026-04-11

### Added
- `score-all` now creates deterministic similarity clusters in the score cache graph, with cluster nodes (`@`) and `HAS` membership edges carrying strength in `d`
- new `clusters` command to inspect top clusters sorted by relevance from the latest score cache snapshot
- `clusters --skill gardener` mode for AI-assisted triage with action-oriented cluster output

### Changed
- `clusters` resolves the latest `<graph>.score.<ts>.kg` automatically so assistants do not need direct cache traversal
- edge type rule enforcement now applies only to built-in core types, allowing custom cluster type `@` membership edges

## [0.2.4] - 2026-04-10

### Added
- always return `score` for `kg <graph> node find` in CLI and JSON output
- add `--debug-score` to expose score breakdown (`raw_relevance`, normalization, lexical/authority components)
- add `ndcg@k` to baseline golden-set metrics alongside hit-rate/top1/MRR

### Changed
- recalibrate find scoring with normalized relevance and capped authority boost (`feedback` + `importance`)
- improve fuzzy ranking coverage for `key_facts`, attached notes, and neighbor context while preserving entity-first ranking
- tighten BM25 lexical boost behavior for phrase/token matching and improve Unicode token handling
- optimize find performance by caching notes/neighbors per query and reusing tokenized BM25 documents with field weighting

## [0.2.3] - 2026-04-08

### Fixed
- restore `graph-example-fridge.json` so the full test suite and packaged crate verification build cleanly again

### Changed
- refine README wording around local-first git-friendly project memory

## [0.2.2] - 2026-04-08

### Changed
- keep `kg --help` focused on command help by disabling the ASCII logo in default output while retaining the banner in code
- refine the README into an MCP-first end-user guide for `kg-mcp`
- document graph storage and git maintenance for `~/.kg/graphs`, including recommended ignores for `*.kgindex`, `*.event.log`, `*.migration.log`, `*.bak`, and `*.bck.*.gz`
- update release docs to match the current `kg-mcp` workflow and Apache 2.0 licensing

## [0.1.18] - 2026-04-07

### Changed
- add ASCII banner to top-level `kg --help`
- refresh `kg --help` command descriptions and examples to match the current preferred `kg graph <graph> ...` workflow
- update MCP tool descriptions and docs to reflect the current tool set, including batch options and deprecated compatibility tools
- rewrite README as an MCP-first end-user guide instead of CLI-first onboarding
- document end-user workflows for generating graphs from docs, querying existing graphs, and updating graph facts through the assistant
- document local graph storage in `~/.kg/graphs`, git usage for `*.kg` graphs, ignoring `*.kgindex` and `*.kglog`, and HTML export tips
- change project license from MIT to Apache 2.0

## [0.1.17] - 2026-04-04

### Fixed
- publish crate under the correct crates.io package name: `kg-cli`

## [0.1.16] - 2026-04-04

### Fixed
- preserve full node IDs (including type prefix) in `.kgindex` for both native and legacy header shapes
- create new graphs as `.kg` by default (instead of `.json`) in the JSON-compatible runtime
- skip empty `E` and `P` lines when serializing `.kg` nodes

### Changed
- make installer script (`curl ... | sh`) the first install option in README for end-user onboarding

## [0.1.15] - 2026-04-04

### Added
- native text `.kg` parser/serializer with deterministic ordering, native note blocks, and edge validity fields (`i`/`x`)
- `.kg` sidecars: `<graph>.kgindex` (lazy rebuild + invalidation) and `<graph>.kglog` (`H`/`F` events)
- config-backed persistent `user_short_uid` in `.kg.toml` used by sidecar logging and MCP feedback writes
- smart JSON->KG migration report at `<graph>.migration.log` with mapping and rewrite statistics
- optional strict KG format mode via `KG_STRICT_FORMAT=1` (field order + length enforcement)
- onboarding docs: getting started guide, troubleshooting guide, doc-to-graph playbook, and ready AI prompt for `kg-mcp`

### Changed
- enforce relation semantic source/target compatibility as validation errors
- default runtime migration now performs semantic conversion from JSON to native text `.kg` instead of raw file copy
- node get path uses kgindex lookup hint with sorted-ID fast path fallback
- README and MCP docs now emphasize `kg graph <graph> ...` command shape and link project AI skills
- repository skills updated to current runtime and supported relation set

### Fixed
- access-log path compatibility between `.json` and `.kg` after migration
- graceful behavior when sidecar paths are missing or unwritable (best-effort sidecar updates)

## [0.1.14] - 2026-03-31

### Fixed
- switch the macOS Intel release runner to the supported `macos-15-intel` GitHub Actions label so multi-arch releases complete successfully

## [0.1.13] - 2026-03-31

### Changed
- build release artifacts for Linux, macOS Intel, and macOS Apple Silicon in GitHub Actions
- publish per-target binaries and update `install.sh` to download the correct asset for the current OS/architecture

## [0.1.12] - 2026-03-31

### Added
- configurable MCP feedback `nudge` probability in `.kg.toml` with default `20` and validation for values from `0` to `100`

### Changed
- show MCP nudges probabilistically based on config while keeping structured feedback metadata available

## [0.1.11] - 2026-03-31

### Changed
- run CI and release workflows on GitHub-hosted `ubuntu-latest` runners instead of self-hosted runners

## [0.1.10] - 2026-03-31

### Added
- per-request debug output for MCP `kg` commands plus richer trace and error metadata

### Changed
- refactor CLI dispatch into app modules and move integration tests out of the main binary
- update GitHub Actions runner labels to match the self-hosted runner setup

## [0.1.8] - 2026-03-25

### Added
- kg_gap_summary tool and kg-assistant skill for collaborative graph improvement
- feedback-summary command with human-readable insights
- shell-like kg MCP tool for multi-command workflows
- kg init prompts and doc skill guidance
- JSON graph storage abstraction
- configurable graph store selection
- first-class notes to graphs
- BM25 search mode
- node rename and graph diff
- graph merge command
- async TUI graph browser
- as-of export from graph backups
- graph backup history command
- diff-as-of for graph backups
- include notes in graph diffs
- show field-level changes in graph diffs
- JSON output for graph history
- event log timeline for temporal queries
- filter timeline snapshots by time range
- redb backend and JSON import/export
- benchmarking suite for large graphs
- UX improvements: optional feedback, edge batch, schema tool, write-time validation

### Changed
- Move feedback-summary under graph subcommand
- Persist feedback signals and add graph backups
- Refactor: remove dead code, fix errors, improve code quality
- Update README: add beta notice, emphasize MCP integration
- Simplify README, add docs/mcp.md
- Add release build, install.sh, and GitHub Actions workflow
- Add release notes
- Add explicit contents:write permission
- Bump version for new release
- Fix README badges
- Fix CI branch and install URL
- Prepare 0.1.4 and 0.1.5 releases for crates.io
- Rename crate to kg-cli for publishing
- Fix clippy warnings and add ops unit tests
- Remove SSH keys from git and add to .gitignore
- Plan future sprints
- Sprints 12, 13, 15, 16, 17: Schema validation, KQL v1, vectors, interop, git-friendly
- Sprint 14: Persistent BM25 index infrastructure
- Sprint 14: integrate persistent BM25 index into search queries

### Fixed
- Fix clippy warnings
- Fix README badges
- Fix CI branch and install URL
