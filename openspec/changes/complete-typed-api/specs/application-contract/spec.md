## ADDED Requirements

### Requirement: Native structured domain data

The CLI and MCP SHALL derive machine-readable knowledge query results and mutations from shared typed application data rather than wrapping serialized JSON in text or parsing presentation output.

#### Scenario: Review and KQL
- **WHEN** a client requests quality review or KQL in machine-readable form
- **THEN** MCP structuredContent SHALL contain native report/query fields and CLI JSON SHALL represent the same semantic data

#### Scenario: Import result
- **WHEN** an import commits successfully
- **THEN** the step SHALL expose typed operation, target, change counts and commit status

### Requirement: Truthful mutation status and request isolation

Mutation steps SHALL propagate storage commit status and coded warnings, including durability uncertainty. Per-command execution options SHALL NOT leak into another request.

#### Scenario: Uncertain durability in script
- **WHEN** a mutation reaches primary commit but directory sync fails
- **THEN** the MCP step SHALL identify durability_uncertain, mark the script erroneous and stop subsequent steps in either script mode without rolling back or retrying the mutation

#### Scenario: Request-local history
- **WHEN** concurrent application requests have different explicit event logging options
- **THEN** each request SHALL use only its own resolved event logging setting
