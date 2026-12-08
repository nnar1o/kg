## ADDED Requirements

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
