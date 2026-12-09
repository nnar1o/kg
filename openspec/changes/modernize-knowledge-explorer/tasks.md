## 1. Interface (first)
- [x] 12.1 Characterize current q/score/default/backend/stale/cleanup bugs; freeze state/message/page-key/effect contract and module skeleton in design.md. Single integration owner commits state.rs/mod.rs/bin boundary before leaf work.
## 2. Terminal and input (parallel leaf)
- [x] 12.2 Implement terminal guard and dirty event loop, staged cleanup on partial init/error/unwind. Injectable failure tests, small-screen safe exit.
- [x] 12.3 Implement focus/key mapping, grapheme editing, horizontal scroll, paste and help; test q, Esc, Ctrl+C/Q, modifiers, modal precedence, detail tab keys and Unicode.
## 3. Snapshot and worker (parallel leaf)
- [x] 12.4 Open backend-aware read-only session; .kg/JSON/redb and alias tests, no writes/logs, release DB handle; actual external writer after open.
- [x] 12.5 Implement cheap metadata hints plus periodic full check/F5, reload priority and generation handshake, unchanged reuse and stale failure; test same-size/coarse-time change, forced refresh and writer busy.
- [x] 12.6 Implement bounded worker mailbox/search/explain messages and stop/restart; deterministic interleave tests (stale before debounce, reload priority, removed group, worker failure), no blocking terminal teardown.
## 4. Search state and UI (parallel leaves; state owner integrates)
- [x] 12.7 Implement per-group draft/revision/page key, debounce/Enter, independent page reuse and lazy invalidation, group add/remove/switch. Counter tests A/B/C edit B only, switch cached group zero, options/snapshot invalidate all lazily.
- [x] 12.8 Implement flags/defaults, algorithm/match switches, Browse/empty groups, shared search and offset pagination; test page boundaries/hidden counts, all strict modes and same API results.
- [x] 12.9 Implement filter modal draft/validation/apply/cancel/reset and exact field focus order; test missing metadata, invalid apply, no score change and pre-limit filter. History modal/50-entry history and query recall in Search; no disk writes.
## 5. Result/diagnostic view (parallel with detail)
- [x] 12.10 Render responsive status/results columns and selected summary with real score, origin, counts, importance/coverage and actual algorithm/config weights; TestBackend 4 sizes, Browse N/A, pending/stale/error.
- [x] 12.11 Implement lazy selected-hit evidence request, render bounded evidence and omission status, invalidate on page/group/selection/snapshot/tab changes; test exact key and no new scoring, no all-page detailed allocation.
## 6. Detail/navigation (parallel leaf)
- [x] 12.12 Implement tabs, scroll/viewport and cached detail layout, all facts/notes/metadata/sources/relations. Test >5 entries, long Unicode, missing values, inert paths and no graph-wide redraw scans.
- [x] 12.13 Implement relation selection/follow/back/forward, bounded history, dangling/cycles and reload pruning; preserve query/group/page; no score fabricated for unscored node.
## 7. Integration and evidence
- [x] 12.14 Run production reducer/worker/view integration, real session/CLI parity across backends, key/focus/render tests, operation counters and UI latency measurement per design.md. Fix defects, report actual p50/p95 and target status.
- [x] 12.15 Implement mandatory Linux real-binary PTY smoke with temp graph, query/score/detail/reload/quit, bounded deadlines/cleanup and termios checks; add CI job after build. Verify --help/invalid args, automated tests on Linux/macOS/Windows. Record other platform PTY limits.
- [x] 12.16 Document docs/tui.md/README/Unreleased, actual shortcuts/flags and freshness/score/page limits; run cargo test --bin kg-tui, real PTY, focused retrieval/persistence/application tests and common gate. Record exact CI/test/benchmark/OpenSpec evidence; archive only verified.
