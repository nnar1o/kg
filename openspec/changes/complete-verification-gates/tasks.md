## 1. CI and MSRV
- [ ] 8.1 Audit and fix CI matrix after sprint 7; run locked tests, strict lint/fmt, bench compile and explicit pipefail. Add test of failing benchmark command through same shell path. Verify all required jobs and metadata; no skip workaround.
- [ ] 8.2 Determine and declare actual minimum Rust version in Cargo.toml and clippy.toml; verify cargo check --locked --all-targets at that version in CI. Document ignored child helper and platform-specific symlink privilege policy.
## 2. Acceptance and quality gate
- [ ] 8.3 Replace old review workflow in agent_workflows.rs with actual quality review, fixed date, before/after byte and finding assertions. Cover expiry, limits and retained unrelated findings via CLI and real MCP. Keep test adapter for existing text response until sprint 9.
- [ ] 8.4 Extend acceptance for snapshot/legacy/commit failure cases from sprint 7; assert persisted state, no write on failure, error codes, isolated workspace and bounded child lifetime. Run agent_workflows and persistence_hardening.
- [ ] 8.5 Ensure release_gate and retrieval_quality execute normal corpus and negative cases; fail on missing/empty fixture or any required negative scenario. Do not alter expected IDs to achieve green.
## 3. Docs and gate
- [ ] 8.6 Correct README, skill, MCP/SCL docs, migration/runbook, changelog history, MSRV and active roadmap links. Execute quickstart examples. No historical archive changes.
- [ ] 8.7 Run common gate and exact commit CI matrix. Save evidence report with test counts, actual platform job URLs, benchmark status, OpenSpec version/validation and known limitations. No completion based solely on archived tasks.
