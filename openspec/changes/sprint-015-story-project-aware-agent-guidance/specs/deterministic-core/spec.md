## ADDED Requirements

### Requirement: Scoped agent guidance
The shipped project guidance SHALL distinguish project knowledge tasks from unrelated tasks, prefer a direct typed search for relevant project work, permit proceeding when knowledge is absent, limit redundant retries, and require verification against current authoritative sources. Guidance SHALL describe configured graph defaults, explicit graph overrides, and optional detail retrieval; routine reads SHALL NOT require schema or help discovery. Knowledge acquisition SHALL remain explicit and verified.

#### Scenario: Project task
- **WHEN** an agent follows the published instructions for a relevant bug or architecture task with a configured graph
- **THEN** the supported workflow SHALL begin with a direct typed search and fetch details only if useful

#### Scenario: Unrelated or unsuccessful search
- **WHEN** a task is unrelated to the graph, or an initial relevant search produces no useful knowledge after at most one reformulation absent new evidence
- **THEN** the guidance SHALL direct the agent to skip or leave KG and continue normal investigation

#### Scenario: Stale knowledge
- **WHEN** a graph record describes an earlier implementation
- **THEN** the guidance SHALL require current-source verification before treating it as current fact or writing a correction
