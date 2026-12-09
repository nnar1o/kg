# retrieval-quality Specification

## Purpose

Lexical retrieval has to be reproducible: one evaluation per query, the same
ordering and scores with or without a persisted index, quality metrics that
measure what they claim, and fixed fixtures plus benchmark commands that can be
re-run on another host. This capability defines those guarantees for find and
for the golden-set baseline.

## Requirements

### Requirement: Single-pass retrieval and stable order

The system SHALL evaluate each find query once and SHALL reuse that result for every output format and diagnostic. Equal scoring results SHALL have a stable canonical-ID tie break.

#### Scenario: Multi-query find
- **WHEN** a request contains two queries and requests JSON output with diagnostics
- **THEN** each query SHALL be evaluated once and logged/rendered counts SHALL agree

#### Scenario: Equivalent cached and uncached data
- **WHEN** the same graph and query are searched using a valid index or the uncached path
- **THEN** ordered results and scores SHALL be equivalent

### Requirement: Correct golden-set metrics

The system SHALL compute nDCG using ideal relevant count min(k, unique expected IDs), independent of how many results were returned.

#### Scenario: Incomplete retrieval
- **WHEN** k is 3, the expected set contains A and B, and the only returned result is A
- **THEN** nDCG SHALL be 1 divided by (1 + 1/log2(3)), not 1

### Requirement: Reproducible retrieval verification

The project SHALL maintain fixed golden fixtures, deterministic regression tests and reproducible benchmark commands for representative stored graphs.

#### Scenario: Candidate comparison
- **WHEN** retrieval code changes
- **THEN** quality metrics and measured performance SHALL be compared with the recorded baseline on equivalent fixtures, with material regressions explicitly reviewed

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

#### Scenario: Filter and page without changing scores
- **WHEN** metadata filters, sort, offset or limit change for the same query, visibility and snapshot
- **THEN** retained hit scores SHALL stay identical and counts SHALL distinguish matches before filtering, total eligible and returned rows

### Requirement: Faithful score explanations

The system SHALL expose optional typed summary, explicit lexical/rule-only/exact-ID origin, original term-group coverage and bounded on-demand direct or neighbor evidence derived from the same search evaluation. It SHALL NOT represent scores as probabilities or add already-applied contributions twice.

#### Scenario: Explain Hybrid result
- **WHEN** an explanation is requested for a Hybrid hit
- **THEN** the report SHALL identify actual BM25 and fuzzy contributions, effective weights, importance and applied authority, and SHALL NOT claim a vector contribution

#### Scenario: Explanation parity
- **WHEN** the same snapshot and query are evaluated with and without explanations
- **THEN** scores, ordered IDs and counts SHALL match and the explanation SHALL identify only actual evidence with safe text boundaries

#### Scenario: Rule-only and exact ID
- **WHEN** a strict predicate accepts a node without positive lexical raw relevance, or EXACT-ID selects a node
- **THEN** the result SHALL distinguish rule_only (normalized relevance zero) or exact_id (explicit rule score) from lexical scoring and SHALL NOT fabricate lexical component values

#### Scenario: Selected hit explanation
- **WHEN** a client requests detailed evidence for a returned summary hit on its original snapshot
- **THEN** the session SHALL produce bounded evidence without reranking, and a request referring to a different snapshot SHALL fail
