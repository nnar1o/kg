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
