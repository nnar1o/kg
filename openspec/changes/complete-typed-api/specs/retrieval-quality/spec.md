## ADDED Requirements

### Requirement: Explicit lexical match modes

The system SHALL offer opt-in ANY, ALL, PHRASE and EXACT-ID matching and explicit exclusions through the shared search request while preserving ordinary ranked query behavior by default. ALL SHALL require one match per original term group in direct node fields or attached notes; synonyms SHALL be alternatives, not extra required groups. Strict technical atoms and Unicode equality SHALL follow search-contract.md.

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

The system SHALL score and normalize before applying metadata and exclusion filters, then sort and page eligible rows deterministically. Metadata-only filters, sort, offset and limit SHALL NOT change retained scores. Counts SHALL distinguish pre-filter matches, filtered total, returned and rendered rows; independent query groups remain separate.

#### Scenario: Eligible result beyond unfiltered limit
- **WHEN** a matching node would be below the unfiltered top K but satisfies the requested filter
- **THEN** it SHALL be considered before applying the filtered limit

#### Scenario: Multiple independent queries
- **WHEN** a client requests multiple independent searches
- **THEN** each SHALL have its own ordered result group, counts and limit

### Requirement: Faithful score explanations

The system SHALL expose optional typed summary, explicit lexical/rule-only/exact-ID origin, original term-group coverage and bounded on-demand direct or neighbor evidence derived from the same search evaluation. It SHALL NOT represent scores as probabilities or add already-applied contributions twice.

#### Scenario: Explain Hybrid result
- **WHEN** an explanation is requested for a Hybrid hit
- **THEN** the report SHALL identify actual BM25 and fuzzy contributions, effective weights, importance and applied authority, and SHALL NOT claim a vector contribution

#### Scenario: Explanation parity
- **WHEN** the same snapshot and query are evaluated with and without explanations
- **THEN** scores, ordered IDs and counts SHALL match and the explanation SHALL identify only actual evidence with safe text boundaries

#### Scenario: Filter and page without changing scores
- **WHEN** metadata filters, sort, offset or limit change for the same query, visibility and snapshot
- **THEN** retained hit scores SHALL stay identical and counts SHALL distinguish matches before filtering, total eligible and returned rows

#### Scenario: Rule-only and exact ID
- **WHEN** a strict predicate accepts a node without positive lexical raw relevance, or EXACT-ID selects a node
- **THEN** the result SHALL distinguish rule_only (normalized relevance zero) or exact_id (explicit rule score) from lexical scoring and SHALL NOT fabricate lexical component values

#### Scenario: Selected hit explanation
- **WHEN** a client requests detailed evidence for a returned summary hit on its original snapshot
- **THEN** the session SHALL produce bounded evidence without reranking, and a request referring to a different snapshot SHALL fail
