## ADDED Requirements

### Requirement: Bounded agent read responses
Typed MCP find/get SHALL enforce a hard budget on UTF-8 bytes of the compact JSON-serialized complete tool result (including text and structured representations, excluding the JSON-RPC envelope). Default budgets SHALL be 1200 and 3000 bytes respectively; callers SHALL be able to request 512..16384 bytes. Text and structured data SHALL mirror the same compact DTO without legacy stdout duplication. Canonical IDs, counts, scores and status SHALL NOT be partially truncated. Explicit legacy script responses SHALL remain compatible; the separate compact-script requirement defines their default presentation.

#### Scenario: Oversized Unicode evidence
- **WHEN** a search or get contains long Unicode text and escaped characters
- **THEN** the complete result SHALL fit the budget, remain valid UTF-8 and JSON, and identify omitted or shortened fields

#### Scenario: Insufficient budget for mandatory identity
- **WHEN** the first eligible hit or requested node's required identity cannot fit the accepted budget
- **THEN** the response SHALL be a bounded coded error, not a successful empty search or truncated ID

#### Scenario: Budgeted page
- **WHEN** only a prefix of requested ranked hits fits
- **THEN** returned SHALL equal transmitted hits, total SHALL remain the eligible count, and next_offset SHALL advance by returned

#### Scenario: Legacy script
- **WHEN** a legacy client requests response_mode:legacy for full detail or executes mutations using kg in legacy mode
- **THEN** legacy result fields and commit/error semantics SHALL remain intact
