## ADDED Requirements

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
