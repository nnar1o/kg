# knowledge-review Specification

## Purpose

Provide deterministic, evidence-based and bounded review of knowledge graph
quality so agents and users can find stale, incomplete or inconsistent
records, ask focused questions and apply explicit corrections — without
autonomous learning, source scanning, AI provider calls or automatic fixes.

## Requirements

### Requirement: Deterministic evidence-based review

The system SHALL provide a bounded read-only review of stored graph quality using explicit rules and existing validation, with stable codes, evidence, severity and actionable questions.

#### Scenario: Expired validity
- **WHEN** a node has valid_to earlier than the requested as_of
- **THEN** the review SHALL return EXPIRED_VALIDITY with the date as evidence and SHALL NOT mark the fact false or delete it

#### Scenario: Bounded review
- **WHEN** more findings exist than the requested limit
- **THEN** the system SHALL return the highest-priority findings in stable order and report the full count

### Requirement: Explicit knowledge correction

The review operation SHALL NOT mutate the graph, execute source scanning, query an AI provider or automatically merge duplicate candidates.

#### Scenario: Review and explicit correction
- **WHEN** an agent reviews a graph, explicitly fixes a missing description via supported CRUD and reviews again with the same as_of
- **THEN** the corrected finding SHALL disappear while unrelated findings and graph knowledge remain intact
