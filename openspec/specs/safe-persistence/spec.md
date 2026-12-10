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

### Requirement: Canonical primary path

The system SHALL use one canonical resolved identity for primary file access, writer locking and derived artifacts. Writing via a supported symlink SHALL update its target without replacing the link itself.

#### Scenario: Alias mutation
- **WHEN** a client writes through a symlink to an existing graph
- **THEN** the symlink SHALL remain intact and both alias and target SHALL read the same committed edit

### Requirement: Non-destructive read and validated migration

Ordinary graph reads SHALL NOT rewrite primary files or create migrated primary files. A format-changing mutation SHALL validate its candidate and preserve the original source with a required backup before publishing a new graph.

#### Scenario: Invalid schema during first mutation
- **WHEN** a named legacy JSON graph has no native target and the applicable schema is invalid
- **THEN** the mutation SHALL fail and neither the source bytes nor the native target SHALL be changed or created

#### Scenario: Read legacy graph
- **WHEN** a client performs find, get or review on a legacy graph
- **THEN** the graph SHALL be readable without rewriting or converting its primary file

### Requirement: Snapshot-bound derived data

A search index SHALL be verified against the exact graph snapshot loaded for that operation, not a later read of the primary file.

#### Scenario: Concurrent same-size update
- **WHEN** reader A loads a graph and writer B changes indexed content without changing node count before A loads the index
- **THEN** reader A SHALL use only an index valid for snapshot A or evaluate A without a persisted index

### Requirement: Explicit durability outcomes

The storage boundary SHALL distinguish committed, not_committed and durability_uncertain outcomes and propagate structured warnings to its caller without relying on stderr parsing.

#### Scenario: Directory sync failure
- **WHEN** primary replacement succeeds and directory sync fails
- **THEN** the result SHALL report durability_uncertain and the caller SHALL NOT treat the write as safely retryable

#### Scenario: Required backup failure
- **WHEN** a required migration backup fails before primary replacement
- **THEN** the result SHALL report not_committed and preserve the original graph

### Requirement: Normalization-aware index verification

A persisted or supplied BM25 index SHALL be verified against its graph snapshot/indexed content, index format and effective normalization/build identity before reuse. Metadata-only refresh SHALL preserve coherent authoritative identity.

#### Scenario: Different synonym settings
- **WHEN** a process opens an unchanged graph with a different effective synonym map from the process that built its index
- **THEN** the old index SHALL be rejected and ordered IDs and scores SHALL equal its own uncached evaluation

#### Scenario: Metadata-only refresh
- **WHEN** indexed fields and build identity remain unchanged after an importance-only write
- **THEN** the refreshed index SHALL remain loadable for the new source fingerprint without rebuilding its token body
