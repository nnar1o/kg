# safe-persistence Specification

## Purpose

Graph persistence has to stay correct when writers race, when a process dies
mid-write, when a custom schema is broken, or when a derived artefact such as
the search index, backup or history fails after the primary graph commit. This
capability defines the locking, validation and commit-outcome guarantees that
keep a graph and its sidecars consistent and truthfully reported, including on
the redb and JSON/`.kg` backends.

## Requirements

### Requirement: Recoverable graph write locking

The system SHALL serialize independent writers to the same resolved graph and release lock ownership on process exit or death without manual lock-file deletion.

#### Scenario: Terminated writer
- **WHEN** a process holding the graph lock is terminated
- **THEN** another process SHALL acquire the lock within the configured timeout and read a valid graph

#### Scenario: Concurrent updates
- **WHEN** two independent writers update different nodes of the same graph successfully
- **THEN** both updates SHALL remain present after reload

### Requirement: Validation before persistence

The system SHALL validate the final candidate graph against built-in constraints and any discovered custom schema before commit.

#### Scenario: Invalid custom schema
- **WHEN** a discovered custom schema cannot be parsed or read and a mutation is requested
- **THEN** the mutation SHALL fail with the schema path and the primary graph SHALL remain unchanged

#### Scenario: Invalid import or merge
- **WHEN** a candidate graph violates applicable constraints
- **THEN** no invalid graph SHALL be committed

### Requirement: Unambiguous primary commit outcome

The system SHALL distinguish pre-commit failure from a committed mutation with a derived-artifact warning and SHALL NOT represent a committed mutation as rolled back.

#### Scenario: Index failure after graph commit
- **WHEN** graph commit succeeds but publishing the index fails
- **THEN** the operation SHALL report a committed result with a warning and subsequent reads SHALL use current graph data rather than stale cached results

#### Scenario: Failure before replacement
- **WHEN** an injected write failure occurs before primary commit
- **THEN** the previous valid graph SHALL remain readable and unchanged

### Requirement: Versioned derived data

The system SHALL verify derived index identity and format version against current graph content before using it.

#### Scenario: Stale or damaged cache
- **WHEN** the current graph and cache fingerprint differ or the cache cannot be decoded
- **THEN** lookup SHALL rebuild or use a correct uncached path without requiring a successful cache write
