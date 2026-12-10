# fix-data-integrity evidence

Date: 2026-12-09
Candidate: worktree `kg-fix-data-integrity`, branch `change/fix-data-integrity`
Base: `3dffe19` (archived baseline through sprint 9)

## Preflight (7.1)

- Audit baseline: CI run `47913867217` failed Windows compilation with E0433 at
  `src/graph_lock.rs:344` and `tests/graph_query.rs:1089`.
- Current source guards every symlink test with `#[cfg(unix)]`; portable path
  canonicalization and lock tests run on all platforms.
- Local cross-target compile:
  `cargo check --locked --all-targets --target x86_64-pc-windows-msvc` — passed
  with no warnings after the final fix.
- No GitHub-hosted CI job was available in this environment. The Windows
  compile evidence is the local MSVC target check; the privileged Windows
  symlink-creation scenario remains unsupported and is covered only by the
  portable canonicalization tests.

## Fixtures and serializer (7.2, 7.3)

- Hand-authored fixtures: `tests/fixtures/data_integrity/legacy_full.json`,
  `legacy_full.kg` (compressed dictionary text) and a hand-written JSON payload
  inserted into redb by the storage unit test.
- `tests/data_integrity.rs` performs field-by-field comparisons for every node,
  edge and note field, including generated `source_files`, importance,
  confidence, provenance, created/validity dates, aliases, facts, edge detail,
  validity, score components, bidirectionality and note metadata.
- Regression coverage: JSON → `.kg`, compressed legacy `.kg` re-save, generated
  record edit, unrelated edit and export/reload. Retired scan/feedback fields
  stay absent.
- Fixed during implementation: generated metadata omission and loss of
  `bidirectional` on non-`~` relations.

## Identity, migration and fail-closed behavior (7.4, 7.5, 7.6)

- One canonical path identity now feeds load, lock, save, backup, sidecars and
  event paths; relative paths use the provided workspace.
- Symlink mutation keeps the link and updates the target; dangling aliases are
  rejected; hard-link writes are refused where link counts are available.
- Reads never migrate. Explicit mutations migrate named legacy JSON with a
  required synced exact-snapshot backup, source+target locks, target recheck,
  validation and retained source JSON.
- Two concurrent migrations are deterministic: both writers succeed and both
  edits survive in one native target.
- Malformed graph/schema, schema-read fault, unreadable schema, invalid
  import/merge and export/split into a primary graph all fail before changing
  the primary bytes.
- Added deterministic `schema_read` seam.

## Snapshot and commit boundary (7.7, 7.8)

- `LoadedGraph` carries the fingerprint of the exact bytes read (file or redb
  transaction payload).
- `load_graph_index` verifies source, indexed content and build identity against
  that snapshot without rereading the primary file.
- Barrier-controlled test: reader A loads, writer B commits different text with
  the same node count, and A's index lookup returns a cache miss.
- Same-basename graphs keep separate index namespaces; missing/corrupt/old
  indexes fall back.
- Storage returns typed `committed` / `durability_uncertain` outcomes with coded
  warnings. PreCommit, Backup, DirSync, IndexWrite, PostCommit, EventLog and
  schema-read seams are covered. No false rollback; committed warnings reach the
  structured result and stderr.
- Platform durability limits documented in `docs/troubleshooting.md`.

## Index build identity (7.9, 7.10, 7.11)

- Effective normalization configuration is captured once; the fingerprint uses
  length-prefixed, sorted canonical inputs (revision, synonyms, expansions,
  stopwords, ordered stems). Default tokenization is unchanged.
- `INDEX_FORMAT_VERSION` is 4. Build identity includes normalization, BM25 field
  weights/parameters and the explicit build revision.
- Source, indexed-content and build identities are stored in one authoritative
  redb metadata record and checked coherent with the token body.
- Metadata-only save reuses the token body byte-for-byte; a different
  `KG_SCORE_SYNONYMS` map in a second process rejects the old index and equals
  its own uncached results.
- Supplied indexes are rejected when graph content differs, even with the same
  node count.

## Test and gate results

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --locked --all-targets -- -D warnings` — passed.
- `cargo test --locked` — passed. Library: 303 passed. Integration suites:
  agent_workflows 11, application_contract 16, baseline 2, cli_smoke 9,
  data_integrity 6, feedback 4, graph_create 2, graph_mutation 13,  graph_quality 14, graph_query 32, mcp_integration 17, persistence_hardening
  31 passed + 1 ignored helper, release_gate 5, retrieval_quality 11,
  review_engine 17, scl 21, search_contract 14, validation_api 2.
- `cargo bench --locked --no-run` — passed.
- `cargo check --locked --all-targets --target x86_64-pc-windows-msvc` — passed.
- `openspec validate fix-data-integrity --strict` — valid.
- `openspec validate --all --strict` — this change passes; other active changes
  retain pre-existing task-group warnings outside this change.
- No archive was performed; the change remains active for review.

## Known limitations

- Windows hosted CI jobs were not executed here; only the MSVC compile target
  was checked locally.
- Windows cannot fsync a directory through `std`; file contents are synced and
  the directory-entry guarantee is documented as weaker.
- Symlink creation on Windows may require a privilege; only the portable
  canonicalization scenario is exercised there.
- Hard-link write aliases are refused on Unix and unsupported/documented where
  link-count metadata is unavailable.
