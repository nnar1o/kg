## ADDED Requirements

### Requirement: Consistent graph discovery and actionable scope recovery
Global CLI graph list, SCL list graphs and MCP graph resource SHALL derive selectable names and paths from one backend-aware read-only inventory. Inventory SHALL exclude non-graph entries, honor configured aliases and use actual resolution precedence. Missing scope SHALL return graph_required with bounded complete selectable name hints when available. Missing explicit graph SHALL NOT fall back.

#### Scenario: Repository artifacts
- **WHEN** a graph directory contains a valid graph, .git, README, arbitrary JSON and a same-suffix directory
- **THEN** only actual readable graphs SHALL be advertised

#### Scenario: Configured alias and duplicate names
- **WHEN** an alias points to a graph and multiple recognized roots contain the same logical name
- **THEN** inventory SHALL include the selectable alias and one entry per name at the selected path

#### Scenario: Missing scope
- **WHEN** no graph is selected and readable graphs exist
- **THEN** graph_required SHALL include up to five valid complete names within the documented byte budget without modifying graphs

#### Scenario: Inventory failure
- **WHEN** scope is missing and discovery fails
- **THEN** graph_required SHALL remain and unavailable discovery SHALL be reported without invented names
