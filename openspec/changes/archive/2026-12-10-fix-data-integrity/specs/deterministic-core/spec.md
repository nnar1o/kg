## ADDED Requirements

### Requirement: Lossless legacy metadata

The system SHALL preserve every supported non-retired semantic field of legacy generated and ordinary records when saving or converting a graph, including source references, confidence, importance, provenance, domain and validity dates.

#### Scenario: Unrelated edit preserves generated metadata
- **WHEN** a graph with a legacy generated record containing non-default metadata is opened and an unrelated node is edited
- **THEN** all supported metadata and links of the generated record SHALL survive reload and only retired control fields SHALL be omitted
