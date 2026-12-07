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
