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
