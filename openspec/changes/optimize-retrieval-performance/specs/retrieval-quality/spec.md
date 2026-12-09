## ADDED Requirements

### Requirement: Reusable snapshot retrieval context

The system SHALL reuse graph lookup and adjacency context across queries in one request and avoid repeated full-graph scans for candidate ID lookup while preserving deterministic scoring and output.

#### Scenario: Multiple queries in a snapshot
- **WHEN** one request executes multiple find queries against one loaded graph
- **THEN** graph context SHALL be constructed once and each query SHALL be scored once

### Requirement: Measured performance improvement

The project SHALL compare indexed, uncached and rendered retrieval plus real CLI/MCP latency on identical fixed workloads and host before and after performance changes, without weakening relevance or persistence invariants.

#### Scenario: Optimization regression
- **WHEN** a candidate changes ranking or breaches the documented performance regression budget
- **THEN** the candidate SHALL NOT be declared verified without correction or explicit reviewed acceptance of the deviation

### Requirement: Snapshot-scoped reusable search session

A read-only search session SHALL reuse one immutable snapshot's lookup context and verified BM25 index across successive queries without repeated index construction or unbounded caches.

#### Scenario: Repeated interactive search
- **WHEN** ten queries are evaluated against one session with changing modes and filters
- **THEN** snapshot context SHALL be constructed once and the BM25 index SHALL be built at most once if needed

#### Scenario: Reload after external edit
- **WHEN** a new snapshot replaces the old one after an external writer changes the graph
- **THEN** subsequent evaluations SHALL use the new snapshot and its matching index and SHALL NOT combine old and new graph data
