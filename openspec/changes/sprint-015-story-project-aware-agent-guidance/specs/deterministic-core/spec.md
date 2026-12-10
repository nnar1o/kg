## ADDED Requirements

### Requirement: Scoped agent guidance
The shipped project guidance SHALL distinguish project-specific, host-specific, general reusable knowledge and tasks without plausible memory need; prefer a direct typed search in the appropriate configured graph for relevant work, permit proceeding when knowledge is absent, limit redundant retries, and require verification against current authoritative sources. Guidance SHALL describe configured graph defaults, explicit graph overrides, and optional detail retrieval; routine reads SHALL NOT require schema or help discovery. Knowledge acquisition SHALL remain explicit and verified, with durable conclusions written to the appropriate graph after significant work, never to an unrelated graph.

#### Scenario: Project task
- **WHEN** an agent follows the published instructions for a relevant bug or architecture task with a configured graph
- **THEN** the supported workflow SHALL begin with a direct typed search and fetch details only if useful

#### Scenario: Host or general task
- **WHEN** a machine-configuration or reusable general-knowledge task has a corresponding configured graph
- **THEN** the guidance SHALL direct the agent to query that graph rather than a project graph or automatically skip KG

#### Scenario: No memory needed or unsuccessful search
- **WHEN** a task has no plausible relevant memory, or an initial relevant search produces no useful knowledge after at most one reformulation absent new evidence
- **THEN** the guidance SHALL direct the agent to skip or leave KG and continue normal investigation

#### Scenario: Cross-session durable knowledge
- **WHEN** verified new host, general or project knowledge is obtained after significant work
- **THEN** guidance SHALL direct the agent to explicitly store the durable facts and sources in the relevant graph, avoiding duplicate nodes and unrelated graph writes

#### Scenario: Stale knowledge
- **WHEN** a graph record describes an earlier implementation
- **THEN** the guidance SHALL require current-source verification before treating it as current fact or writing a correction
