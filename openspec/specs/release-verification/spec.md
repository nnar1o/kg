# release-verification Specification

## Purpose

Release readiness must rest on evidence that anyone can reproduce offline: real
CLI and stdio MCP processes exercising complete agent workflows, a deterministic
retrieval-quality gate with fixed fixtures, and a documented platform matrix
that states what was actually run. This capability defines the acceptance suite
and the release gates that turn those checks into a go/no-go decision.

## Requirements

### Requirement: Offline end-to-end agent verification

The project SHALL verify complete agent workflows through real CLI and stdio MCP processes using isolated fixtures and deterministic scripted clients.

#### Scenario: Complete project memory workflow
- **WHEN** the acceptance client creates, populates, queries, validates and reopens a graph
- **THEN** expected knowledge, typed results, scope isolation and persistent state SHALL be verified without a live AI provider

#### Scenario: Error recovery workflow
- **WHEN** an acceptance workflow triggers invalid schema, stale cache or a failed script step
- **THEN** it SHALL assert the documented error/commit state and verify graph integrity after recovery

### Requirement: Verifiable release gates

The project SHALL run tests, strict lint, formatting, deterministic retrieval quality and documented platform verification before declaring a release ready.

#### Scenario: Missing quality fixture
- **WHEN** a required fixture is absent or evaluates zero positive cases
- **THEN** the quality gate SHALL fail rather than report success

#### Scenario: Incomplete platform evidence
- **WHEN** a required platform check has not run or fails
- **THEN** the release report SHALL identify it as unverified or failed and SHALL NOT label the release ready

### Requirement: Mandatory failing gates

The project SHALL propagate test, lint, formatting and benchmark failures, verify the declared minimum Rust version, and require successful CI for each documented required platform on the exact candidate commit.

#### Scenario: Benchmark process fails
- **WHEN** the benchmark process exits nonzero while its output is piped to a log
- **THEN** the CI job SHALL fail

#### Scenario: Platform build fails
- **WHEN** the required Windows, Linux or macOS test job fails to compile or execute
- **THEN** release readiness SHALL be false and the failed job SHALL be identified in the evidence report

### Requirement: Actual review acceptance

Acceptance SHALL exercise the real quality review command through CLI and MCP using deterministic fixtures and assert findings and persisted graph state.

#### Scenario: Correct one finding
- **WHEN** the acceptance client runs quality review, performs an explicit correction and reviews again at the same timestamp
- **THEN** the targeted finding SHALL disappear, unrelated findings SHALL remain and each review SHALL leave graph bytes unchanged

### Requirement: Evidence-based release candidate

A release candidate SHALL have consistent version metadata, declared compatibility changes, verified artifact checksums, migration/backup and rollback evidence, and successful required checks for the exact candidate commit.

#### Scenario: Missing platform artifact or rollback evidence
- **WHEN** a required artifact or migration/rollback check has not been verified
- **THEN** the candidate SHALL be NOT_READY with the missing evidence explicitly identified

### Requirement: Separate publication authorization

Preparing a release candidate SHALL NOT create a tag, publish release artifacts or upload registry packages without separate explicit authorization.

#### Scenario: Candidate is ready
- **WHEN** all release candidate checks pass
- **THEN** the project SHALL report READY_FOR_TAG and SHALL NOT publish automatically

### Requirement: Real terminal release acceptance

Release readiness SHALL require passing real Linux PTY acceptance against the staged kg-tui binary, including search, score inspection, reload and terminal restoration, in addition to platform automated tests.

#### Scenario: Missing real TUI evidence
- **WHEN** only TestBackend rendering passed but the required real terminal smoke has not passed on the candidate
- **THEN** the candidate SHALL be NOT_READY

### Requirement: Read-only longitudinal usage analysis
The project SHALL provide an opt-in standalone local analyzer of a user-supplied derived usage database, with validated schema mapping, immutable input, explicit denominators and missing-data reporting. It SHALL NOT collect production telemetry, access raw conversation history automatically, upload private data, or claim a verified real schema without evidence.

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
