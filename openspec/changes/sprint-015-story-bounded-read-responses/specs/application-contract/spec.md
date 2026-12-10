## ADDED Requirements

### Requirement: Bounded agent read budgets
Typed MCP find/get SHALL enforce a hard budget on UTF-8 bytes of the compact JSON-serialized complete tool result, including text and structured representations and excluding the JSON-RPC envelope. Find SHALL default to 1200 bytes and get to 3000 bytes; callers SHALL be able to request 512..16384 bytes.

#### Scenario: Oversized Unicode evidence
- **WHEN** a search or get contains long Unicode text and escaped characters
- **THEN** the complete result SHALL fit the budget, remain valid UTF-8 and JSON, and identify omitted or shortened fields

#### Scenario: Insufficient budget for mandatory identity
- **WHEN** the first eligible hit or requested node's required identity cannot fit the accepted budget
- **THEN** the response SHALL be a bounded coded error, not a successful empty search or truncated ID

#### Scenario: Budgeted page
- **WHEN** only a prefix of requested ranked hits fits
- **THEN** returned SHALL equal transmitted hits, total SHALL remain the eligible count, and next_offset SHALL advance by returned

### Requirement: Mirrored compact reads preserve identity
Text and structured data SHALL mirror the same compact DTO without legacy stdout duplication. Canonical IDs, counts, scores and status SHALL NOT be partially truncated.

#### Scenario: Text and native parity
- **WHEN** a client reads either the text content or the structured representation of a bounded read
- **THEN** both SHALL parse to the same DTO with complete canonical IDs, counts, scores and status

### Requirement: Legacy script responses stay compatible
Explicit legacy script responses SHALL remain compatible; the separate compact-script requirement defines their default presentation.

#### Scenario: Legacy script
- **WHEN** a legacy client requests response_mode:legacy for full detail or executes mutations using kg in legacy mode
- **THEN** legacy result fields and commit/error semantics SHALL remain intact
