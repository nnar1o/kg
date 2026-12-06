## 1. Legacy graph fixtures and compatibility (first)

- [ ] 1.1 Add fixture-based tests in tests/graph_mutation.rs and tests/graph_query.rs: a legacy .kg (including compressed generated text), legacy JSON and redb graph with generated records, ordinary linked node, note, source, scan fields and nonzero feedback metadata. Compare semantic content before/after explicit save/export/reload; exclude only documented retired fields and operational timestamps. Assert no implicit filesystem traversal even for a missing source or symlink.
- [ ] 1.2 In graph.rs/storage.rs/validate.rs preserve legacy type, relation, ID and dictionary decoding; accept and ignore retired metadata keys in .kg, JSON/redb and migration. Remove scanner/feedback fields from active model/defaults/serializer. Verify old F log entries are not applied. Preserve internal graph metadata and ordinary facts, notes, edges and provenance. Run cargo test --test graph_mutation and --test graph_query.

## 2. Remove filesystem indexing (leaf work can run beside 3)

- [ ] 2.1 Delete src/auto_update.rs, src/code_symbols.rs, src/document_sections.rs and only their dedicated tests; remove imports/modules/callers. Remove GraphCommand::Update, UpdateArgs, scan flags and execute_update, including help/SCL/schema route entries. Remove dependencies and update Cargo.lock with Cargo.
- [ ] 2.2 Remove scanner ownership checks in ops.rs for existing static legacy records; retain integrity and schema validation. Replace auto-update tests with legacy read/edit/remove tests and ordinary CRUD regression tests. No source path I/O from read, search or explicit edit. Assert update command and scan flags fail without changing graph.
- [ ] 2.3 Verify cargo tree contains no tree-sitter crates; inspect rg for auto_update_graph, extract_code_symbols, parse_document_sections, scan_ignore_unknown and ownership messages. Only narrowly scoped compatibility decoder/test/documented migration references may remain.

## 3. Remove feedback and adaptive rank learning

- [ ] 3.1 Delete FeedbackState, feedback batch handlers, sampling, passive tracking, UID/TTL machinery, retrospective MCP prompt and feedback branches in kg-mcp.rs; keep three tools, graph scoping, error handling, strict and best_effort. Remove SCL Feedback variant/parser, legacy feedback lines and flags, CLI feedback-log/summary commands and associated lib.rs/app handlers/config/env/tests. Do not remove ordinary access diagnostics or event logs.
- [ ] 3.2 Remove feedback_score/count/last_ts_ms from active NodeProperties/EdgeProperties and feedback boost/debug/render output from output.rs. Keep importance_boost, BM25/fuzzy, vector import/search, deterministic score-all and baseline golden metrics. Update baseline schema/docs/test to omit feedback and feedback-derived cost fields.
- [ ] 3.3 Add tests: identical graph/query/importance yields same IDs/scores/order despite different historical feedback values or F log entries; no feedback keys in MCP responses, help, schema or current exports; removed commands/flags return non-success; repeated find/get does not change graph bytes, node importance or ranking. Preserve MCP CRUD/scope/strict tests and access logging tests. Run cargo test --test mcp_integration, --test scl and --test baseline; replace tests/feedback.rs with focused negative regression coverage.
- [ ] 3.4 Review rg of feedback/nudge/with-feedback/skip-feedback/requires_feedback across src/Cargo and active skill; classify any remaining matches (legacy decode/test only). No live feedback state or ranking path.

## 4. Documentation, examples and integration (after 1–3)

- [ ] 4.1 Complete supported-feature and command reference, README quickstart, config, MCP three-tool help, SCL/KQL, skill/init prompt, examples and troubleshooting. Explicitly document current graph scoping, import, search modes, storage and migration. Test documented commands against isolated sample graph with CLI and real stdio MCP.
- [ ] 4.2 Mark or archive superseded plans and scanner-only task directories, update links; docs/sprint-plan.md and docs/memory-sprint-plan.md point to openspec/README.md. Preserve historical changelog and unrelated active docs. FUSE/SDK remain excluded. Add Unreleased migration section. Stop tracking cache artifacts without deleting local user data.
- [ ] 4.3 Run common sprint gate in openspec/README.md; inspect final diff, cargo tree and CLI/MCP help, validate OpenSpec; record test counts, migration fixture results and any intentionally retained compatibility code. No later-sprint implementation.
