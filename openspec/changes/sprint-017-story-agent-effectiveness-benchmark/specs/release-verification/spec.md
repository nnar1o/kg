## ADDED Requirements

### Requirement: Paired external agent effectiveness evaluation
The project SHALL provide an opt-in external benchmark harness comparing identical task fixtures, model settings and independent fresh workspaces with and without KG. Grading SHALL use frozen independent expected outcomes. Reports SHALL distinguish correctness, attempted calls, genuine errors, legitimate no-matches, measured token usage, response bytes, wall time and missing data. Mock execution SHALL be deterministic and offline; live provider execution SHALL be explicitly initiated outside production KG and SHALL NOT be required for ordinary CI.

#### Scenario: Paired runs
- **WHEN** the same task and repeat execute in KG and no-KG arms
- **THEN** isolated sessions, equivalent seed evidence, identical model settings and the same independent grader SHALL be used, with pairwise results reported

#### Scenario: Missing usage or failed agent
- **WHEN** a run times out, fails, emits malformed output or lacks provider usage
- **THEN** the report SHALL preserve the attempt, classify its failure, mark unavailable metrics as missing and SHALL NOT claim a successful live effectiveness result from incomplete evidence

#### Scenario: Legitimate empty search
- **WHEN** KG returns an ordinary successful no-match result
- **THEN** it SHALL NOT be counted as an MCP error

#### Scenario: Offline and live evidence separation
- **WHEN** only deterministic fake-adapter runs are available
- **THEN** offline harness verification MAY pass but live effectiveness SHALL be marked NOT_RUN or LIVE_NOT_PROVEN, and no provider costs SHALL be incurred by CI
