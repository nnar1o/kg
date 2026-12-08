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
