# application-contract Specification

## Purpose

Define the shared execution boundary between the CLI and MCP: one normalized
command model, typed domain results (find hits, nodes, statistics, mutations,
validation and graph lists), stable error categories and explicit graph scope.
Presentation layers render the same typed results instead of parsing text, so
CLI and MCP behavior cannot drift.

## Requirements

### Requirement: Shared application execution

CLI and MCP SHALL execute the same normalized application commands and obtain typed domain results before presentation.

#### Scenario: Equivalent commands
- **WHEN** equivalent CLI and MCP/SCL operations execute on equivalent graphs with equal settings
- **THEN** semantic results, ordered IDs, scores and mutation outcomes SHALL match

### Requirement: Stable structured errors and results

The MCP script response SHALL expose per-step typed data or a stable error code and actionable message, plus commit status and warnings where relevant.

#### Scenario: Unicode validation error
- **WHEN** a command produces a long error containing non-ASCII characters
- **THEN** the response SHALL remain valid UTF-8, report the error and not panic

#### Scenario: Strict versus best effort
- **WHEN** a three-command script has a failing second operation
- **THEN** strict mode SHALL stop before the third operation, best_effort SHALL attempt it, and both SHALL retain any committed first operation and mark the failed step as error

### Requirement: Explicit graph scope

Graph-scoped MCP operations SHALL require an explicit graph scope; scope SHALL NOT leak across requests.

#### Scenario: Temporary canonical override
- **WHEN** a script selects graph A, executes one explicitly graph-B command, then runs an unprefixed command
- **THEN** the explicitly scoped command SHALL operate on B and the final command on A

#### Scenario: Missing graph
- **WHEN** a new MCP request executes a graph-scoped command without a graph argument, use directive or canonical graph prefix
- **THEN** it SHALL fail with graph_required without mutating any graph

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
