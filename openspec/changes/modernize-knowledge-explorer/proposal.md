## Why

kg-tui currently discards scores (Vec<Node>), lacks Hybrid, defaults to different Feature visibility than CLI, bypasses the backend loader (redb fails), queues stale queries, exits on typing q and can leave the terminal in raw mode after errors. Its detail view truncates facts, notes and relations and offers no scroll, filters, graph navigation or reload. The shared search and snapshot session from sprints 9–11 make a focused read-only Knowledge Graph Explorer & Search Debugger possible.

## What Changes

- Correct terminal lifecycle, editable input, latest-wins asynchronous search, backend-aware read-only loading and reload.
- Ranked results with score, importance, match coverage, total/shown, search timing; Hybrid default and live algorithm/match/filter/sort controls.
- Score inspector with actual components, effective weights and direct/neighbor evidence, independent multi-query groups, Browse mode.
- Full scrollable node metadata, facts, notes, sources and navigable incoming/outgoing relations with history.
- Deterministic state/render/worker tests and documented keyboard workflow.

## Capabilities

### New Capabilities
- `knowledge-explorer-tui`: read-only interactive graph exploration and search diagnostics.

### Modified Capabilities
- None; consume the shared retrieval and application contracts from earlier sprints.

## Impact

src/bin/kg-tui.rs, new src/tui modules, shared search session API, tests, README and docs/tui.md. Keep Ratatui/Crossterm and existing executable, no GUI, graph editing, feedback, automatic code indexing, external LLM, source execution or custom TUI search engine. Depends on: evaluate-agent-memory-quality.
