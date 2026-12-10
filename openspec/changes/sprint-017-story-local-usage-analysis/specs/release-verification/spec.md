## ADDED Requirements

### Requirement: Read-only longitudinal usage analysis
The project SHALL provide an opt-in standalone local analyzer of a user-supplied derived usage database, with validated schema mapping, immutable input, explicit denominators and missing-data reporting. It SHALL distinguish actual error rates, retry chains, KG-first coverage, observed cross-session committed knowledge reuse and response-size units from semantic relevance or causal effectiveness. It SHALL NOT collect production telemetry, access raw conversation history automatically, upload private data or claim a verified real schema without evidence.

#### Scenario: Monthly report
- **WHEN** a valid mapped derived usage database and UTC date window are supplied
- **THEN** the report SHALL expose reproducible monthly counts, error/retry classes, output and meta shares, and measured reuse/coverage where supported without modifying input

#### Scenario: Missing schema or metric
- **WHEN** required mapping fields are absent or optional graph, token, node or all-tool sequence evidence is unavailable
- **THEN** required schema validation SHALL fail or optional metrics SHALL be marked unavailable rather than fabricated

#### Scenario: Cross-session reuse
- **WHEN** a committed node is later read in a different session on the same graph with observed ordering
- **THEN** it SHALL count as observed reuse without being mislabeled as proof of time savings or semantic accuracy

#### Scenario: Offline verification
- **WHEN** the analyzer runs on synthetic fixture views only
- **THEN** it SHALL verify exact known aggregates and privacy/read-only invariants while real-input verification remains explicitly unverified
