## 1. Contract and version
- [x] 13.1 Verify tags/versions and choose proposed 0.4.0 if unused; align Cargo.toml/Cargo.lock/server.json and current docs. Reconcile historical changelog, document breaking changes and MSRV. Do not create tag.
- [x] 13.2 Review current specs, CLI/MCP help/schema and migration compatibility; run quickstart and typed response tests, compare release docs with actual interfaces including docs/tui.md and search/explanation options.
## 2. Artifact and migration verification (parallel)
- [x] 13.3 Build/stage kg, kg-mcp and kg-tui for documented targets on available CI runners, generate/verify checksum manifest, validate packaging and installer using temp HOME, including missing/bad checksum and interrupted install. Audit publish workflow conditions without publishing.
- [x] 13.4 Perform backup/migration/restore drill with representative legacy files; compare all supported semantic fields and verify restored original graph. If previous binary unavailable record rollback execution unverified and do not claim tested.
## 3. Real TUI acceptance
- [ ] 13.5 Run mandatory Linux PTY smoke against staged/installed kg-tui on candidate, isolated fixtures, real search/score/detail/reload/quit and terminal restoration. Verify platform automated tests and sprint 12 latency/counter evidence; record actual commands, exit and transcript summary. No substitute render-only test.
## 4. Release candidate gate
- [ ] 13.6 Run full common gate, locked build, MSRV, all active specs validation, exact candidate CI, retrieval corpus, performance and real TUI evidence review. Do not mark ready for skipped/failed required checks.
- [ ] 13.7 Write release-candidate.md with evidence and READY_FOR_TAG/NOT_READY, confirm final commit CI status, record remaining issues. Archive only verified work. Stop before tagging or publishing.
