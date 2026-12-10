## ADDED Requirements

### Requirement: Agent-facing context budget
The project SHALL measure complete typed MCP result bytes and relevant evidence coverage against fixed fixtures and corresponding legacy responses. It SHALL distinguish full wire bytes, serialized result bytes and measured model token usage. Compact packing SHALL preserve ordered identity before optional evidence and SHALL NOT evaluate a query again to fit a budget.

#### Scenario: Context comparison
- **WHEN** compact typed reads and legacy reads are evaluated against equivalent queries and graph snapshots
- **THEN** the gate SHALL verify hard caps, ordered identity preservation and conditional expected-ID coverage and report comparable size distributions without changing frozen expectations
