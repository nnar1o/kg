## ADDED Requirements

### Requirement: Explicit lexical match modes

The system SHALL offer opt-in ANY, ALL, PHRASE and EXACT-ID matching and explicit exclusions through the shared search request while preserving ordinary ranked query behavior by default. ALL SHALL require one match per original term group in direct node fields or attached notes; synonyms SHALL be alternatives, not extra required groups.

#### Scenario: Terms distributed across fields
- **WHEN** a query contains database and migration in ALL mode, one node has both terms across its fields or notes and another matches only database or a neighbor
- **THEN** only the directly qualifying node SHALL be eligible

#### Scenario: Numeric and phrase discrimination
- **WHEN** explicit matching searches HTTP 401 or a contiguous phrase and the graph also contains HTTP 403 and noncontiguous terms
- **THEN** numeric terms SHALL remain significant and PHRASE SHALL require contiguous tokens within one field

#### Scenario: Explicit exclusion and exact ID
- **WHEN** a client supplies a repeatable exclusion or EXACT-ID mode
- **THEN** excluded direct matches SHALL be absent and EXACT-ID SHALL return at most the normalized requested ID

### Requirement: Shared filtering and sorting

The system SHALL apply validated type, metadata and validity predicates and deterministic sorting to eligible matches before the per-query limit. It SHALL report total eligible and shown counts independently and keep each independent query result separate.

#### Scenario: Eligible result beyond unfiltered limit
- **WHEN** a matching node would be below the unfiltered top K but satisfies the requested filter
- **THEN** it SHALL be considered before applying the filtered limit

#### Scenario: Multiple independent queries
- **WHEN** a client requests multiple independent searches
- **THEN** each SHALL have its own ordered result group, counts and limit

### Requirement: Faithful score explanations

The system SHALL expose optional typed score components, original term-group coverage and bounded direct or neighbor evidence derived from the same search evaluation. It SHALL NOT represent scores as probabilities or add already-applied contributions twice.

#### Scenario: Explain Hybrid result
- **WHEN** an explanation is requested for a Hybrid hit
- **THEN** the report SHALL identify actual BM25 and fuzzy contributions, effective weights, importance and applied authority, and SHALL NOT claim a vector contribution

#### Scenario: Explanation parity
- **WHEN** the same snapshot and query are evaluated with and without explanations
- **THEN** scores, ordered IDs and counts SHALL match and the explanation SHALL identify only actual evidence with safe text boundaries
