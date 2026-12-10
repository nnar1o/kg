# deterministic-core Specification

## Purpose

Define the supported core of KG: explicit knowledge management, feedback-free deterministic retrieval, backward-readable legacy graph files, and an accurate public interface that never presents removed scanner or feedback features as active.

## Requirements

### Requirement: Explicit knowledge acquisition

The system SHALL store and mutate knowledge only through explicit graph operations and explicit imports; it SHALL NOT scan directories, extract code symbols, or automatically generate document sections.

#### Scenario: Source references are inert
- **WHEN** a graph containing a source path or legacy generated record is opened, searched or edited
- **THEN** the system SHALL NOT traverse the referenced directory or read referenced source content automatically

#### Scenario: Removed scanner command
- **WHEN** a client invokes the former graph update command or scanner-only option
- **THEN** it SHALL receive an unsupported-command or invalid-argument error and the stored graph SHALL remain unchanged

### Requirement: Deterministic feedback-free retrieval
The system SHALL rank results from the current graph, query and explicit retrieval settings, including manually assigned importance; it SHALL NOT use historical feedback, usage-driven learning or feedback-induced metadata.

#### Scenario: Historical feedback has no influence
- **WHEN** two semantically identical graphs differ only in retired feedback metadata or log contents
- **THEN** the same query and settings SHALL produce identical ordered result IDs and scores

#### Scenario: Removed feedback protocol
- **WHEN** an MCP client lists tools or executes an ordinary find/get
- **THEN** exactly kg, kg_help, kg_schema, kg_find, kg_get and kg_node_add SHALL be exposed as tools and no feedback obligation or requires_feedback field SHALL be returned

#### Scenario: Removed feedback operation
- **WHEN** a client sends a former feedback command, line or option
- **THEN** it SHALL receive an error without changing the graph or its ranking state

### Requirement: Legacy knowledge preservation

The system SHALL read legacy supported graph formats, including stored generated records and compressed dictionaries, without executing the removed features. It SHALL preserve ordinary knowledge and connections on explicit mutation and round-trip while omitting only retired scanner/feedback control metadata.

#### Scenario: Old graph round-trip
- **WHEN** a legacy graph with generated records, manual relations and notes is read and explicitly saved
- **THEN** existing semantic records, IDs, relations, notes, facts and source references SHALL survive and retired control fields SHALL NOT be emitted

### Requirement: Accurate public documentation

The project SHALL document only supported workflows as active features, explicitly identify removed interfaces and preserve historical records without presenting them as active plans.

#### Scenario: New agent setup
- **WHEN** a client follows the current README, skill and MCP examples
- **THEN** it SHALL be able to create, search, edit and validate an isolated graph using supported commands without indexing or feedback

### Requirement: Lossless legacy metadata

The system SHALL preserve every supported non-retired semantic field of legacy generated and ordinary records when saving or converting a graph, including source references, confidence, importance, provenance, domain and validity dates.

#### Scenario: Unrelated edit preserves generated metadata
- **WHEN** a graph with a legacy generated record containing non-default metadata is opened and an unrelated node is edited
- **THEN** all supported metadata and links of the generated record SHALL survive reload and only retired control fields SHALL be omitted

### Requirement: Current documentation and active plan

The project SHALL keep active roadmap links, quickstart, migration guidance, supported commands and release runbook aligned with the actual current implementation and distinguish archived work from verified release readiness.

#### Scenario: Archived sprint
- **WHEN** a change is archived
- **THEN** the active roadmap SHALL no longer list it as pending and its historical link SHALL resolve to the archived record
