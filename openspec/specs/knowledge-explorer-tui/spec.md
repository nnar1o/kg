# knowledge-explorer-tui Specification

## Purpose

Define the read-only interactive Knowledge Graph Explorer and Search Debugger:
backend-aware graph loading, shared search options, truthful score inspection,
complete scrollable knowledge browsing and a safe terminal lifecycle. The TUI
visualizes the same search semantics as the CLI and MCP without ever modifying
primary knowledge.

## Requirements

### Requirement: Backend-aware read-only graph exploration

The TUI SHALL load the same named or explicit-path graph through the shared backend-aware snapshot API as CLI and SHALL NOT modify primary knowledge during browsing, searching or reloading.

#### Scenario: redb and legacy graph
- **WHEN** the user opens a redb graph or readable legacy JSON graph and searches it
- **THEN** the TUI SHALL display results from the correct snapshot without attempting to parse redb as text or rewriting the legacy graph

### Requirement: Responsive and generation-safe search

The TUI SHALL debounce edits per query group, retain one bounded pending work slot with reload priority, invalidate superseded group revisions immediately and accept results only for the matching page key and current snapshot.

#### Scenario: Stale result before debounce
- **WHEN** a previous search completes after the user edits or clears the query but before the new debounced request is dispatched
- **THEN** the old result SHALL NOT replace current results or become a selectable current match

#### Scenario: External update and reload
- **WHEN** the graph is changed by another process and the TUI reloads
- **THEN** the next current result SHALL use the new snapshot and corresponding index, or the UI SHALL visibly mark the retained previous snapshot stale if reload fails

### Requirement: Shared interactive search options

The TUI SHALL support Hybrid, BM25 and Fuzzy, shared match modes, filters, sort and offset paging, and independent query groups with bounded per-group page reuse and matched/total/returned counts. Its default search semantics SHALL match the CLI except for the documented result limit and presentation.

#### Scenario: Multi-keyword and filter
- **WHEN** a user selects ALL, enters two words and applies a type or metadata filter
- **THEN** the displayed eligible IDs, order and counts SHALL equal the shared search API for those options

#### Scenario: Independent search groups
- **WHEN** the user adds two separate query groups
- **THEN** each SHALL retain its own query and result counts without merging scores across queries

### Requirement: Truthful score inspection

The TUI SHALL display actual score/origin, importance, coverage, measured components and configured weights separately. Detailed evidence SHALL be requested only for the selected hit and SHALL NOT compute another ranking.

#### Scenario: Inspect a Hybrid hit
- **WHEN** the user selects a scored Hybrid result and opens Score
- **THEN** the UI SHALL display the actual normalized relevance, applied importance/authority and effective algorithm weights, distinguish direct and neighbor evidence and not present the score as confidence or probability

#### Scenario: Unscored node
- **WHEN** a user browses without a query or follows a relation to a node outside the result set
- **THEN** the UI SHALL identify its score as not applicable rather than fabricate a value

### Requirement: Complete scrollable knowledge inspection

The TUI SHALL provide access to all supported stored facts, notes, source references, metadata and incident relations of a selected node, with scrollable detail panes and navigable relations.

#### Scenario: Long node and linked navigation
- **WHEN** a node contains more than five facts or notes and has a linked neighbor
- **THEN** all entries SHALL be accessible by scrolling and following the relation SHALL open the neighbor while back navigation restores the previous node and search

### Requirement: Safe terminal lifecycle and text input

The TUI SHALL restore terminal state on normal exit, partial initialization failure and recoverable error or unwind. Printable characters SHALL edit text in text focus, and controls SHALL be discoverable.

#### Scenario: Typing q
- **WHEN** the search field has focus and the user types query
- **THEN** the character q SHALL be inserted and SHALL NOT exit the application

#### Scenario: Failed drawing
- **WHEN** drawing fails after the terminal entered raw alternate-screen mode
- **THEN** the terminal guard SHALL restore all successfully changed terminal settings before the application exits

### Requirement: Independent query page reuse

The TUI SHALL retain one bounded valid page per query group and SHALL NOT reevaluate unrelated groups on editing one group. Shared option or snapshot changes SHALL invalidate all groups and evaluate only the active group until another is selected.

#### Scenario: Edit group B
- **WHEN** groups A, B and C have valid pages and the user edits B
- **THEN** only B SHALL be searched and switching to unchanged A or C SHALL reuse its page

#### Scenario: Page and explanation invalidation
- **WHEN** the user moves to another page or group while evidence for the old selection is pending
- **THEN** the old evidence SHALL NOT be displayed for the new selection

### Requirement: Bounded freshness checks

The TUI SHALL use cheap background change hints, bounded periodic full verification even if hints do not change, and unconditional full verification on manual reload, never hashing the whole graph on the UI thread. Unsupported hints SHALL NOT cause full reads every second.

#### Scenario: Same-size external edit
- **WHEN** metadata hints remain unchanged but graph content changes
- **THEN** periodic full verification or F5 SHALL detect the new snapshot and invalidate old pages

### Requirement: Verified interactive terminal behavior

The project SHALL run deterministic state/render tests and a real Linux PTY smoke of the kg-tui binary with isolated fixtures and bounded deadlines.

#### Scenario: Real terminal search and exit
- **WHEN** the acceptance harness types a query including q, inspects score, reloads and quits
- **THEN** actual expected result/score SHALL be displayed and the process SHALL exit with terminal state restored
