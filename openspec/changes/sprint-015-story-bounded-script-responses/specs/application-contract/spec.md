## ADDED Requirements

### Requirement: Compact legacy MCP responses and explicit expansion
The existing kg, kg_help and kg_schema SHALL default to compact responses with documented complete serialized result budgets. Explicit legacy response mode SHALL preserve previous result shapes and unrestricted detail. Compact presentation SHALL preserve operation semantics, coded errors and authoritative write receipts; it SHALL NOT hide or retry a commit. Mandatory receipt overflow SHALL be explicitly indicated.

#### Scenario: Large read
- **WHEN** a compact script returns a large subgraph, list or query
- **THEN** its complete read-only result SHALL fit the budget, limit typed read collections to the documented row cap and identify omissions without corrupting native JSON or inventing counts

#### Scenario: Read followed by write
- **WHEN** a script performs a large read and a committed, failed or uncertain write
- **THEN** optional read payload SHALL be packed or omitted while every authoritative write receipt and actual step outcome SHALL remain visible

#### Scenario: Mandatory overflow
- **WHEN** required receipts alone cannot fit the target
- **THEN** complete receipts SHALL be returned with budget_exceeded and no retry

#### Scenario: Reference calls
- **WHEN** kg_help or kg_schema is called without explicit legacy expansion
- **THEN** a compact synopsis or summary SHALL be returned with access to full live reference

#### Scenario: Legacy mode
- **WHEN** the caller explicitly selects legacy mode
- **THEN** previous result format and execution semantics SHALL remain available
