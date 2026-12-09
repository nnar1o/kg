## ADDED Requirements

### Requirement: Representative offline memory evaluation

The project SHALL maintain fixed task-oriented corpora for architecture, debugging and decisions with independently specified expected evidence, positive, negative and multi-relevant cases, and reproducible per-mode retrieval metrics.

#### Scenario: Invalid corpus
- **WHEN** a required corpus is missing, a positive expectation references a missing node or minimum coverage is not met
- **THEN** the evaluation gate SHALL fail

#### Scenario: Context cost
- **WHEN** compact and full CLI/MCP outputs are compared for the same query
- **THEN** the report SHALL record actual output bytes and relevant evidence coverage and SHALL distinguish byte counts from measured token counts

### Requirement: Frozen oracle and quality thresholds

Expected IDs and category coverage SHALL be fixed before tuning, with documented quality thresholds and negative-case checks enforced in offline tests.

#### Scenario: Ranking quality regresses
- **WHEN** a candidate fails a required quality threshold or changes expected answers solely to make the gate pass
- **THEN** the change SHALL NOT be declared verified

### Requirement: Explicit search regression corpus

The project SHALL maintain an independently frozen explicit-search corpus covering at least the shared search-contract.md oracle, technical and Unicode tokens, term groups, phrases, numbers, exclusions, exact IDs, metadata filters, paging, ordering and explanations in addition to ranked relevance metrics.

#### Scenario: Numeric and filtered false positives
- **WHEN** the explicit corpus evaluates all lexical algorithms with fixed expected eligible IDs
- **THEN** incorrect numeric matches, excluded IDs, neighbor-only ALL matches or pre-limit filtering failures SHALL fail the gate
