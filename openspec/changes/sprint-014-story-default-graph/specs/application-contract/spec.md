## MODIFIED Requirements

### Requirement: Explicit graph scope
Graph-scoped MCP operations SHALL resolve one graph in descending priority: explicit per-command scope, current use directive, explicit request graph, then immutable configured instance default. Scope SHALL NOT leak across requests. A provided invalid or missing selected graph SHALL NOT fall back to another graph. Global operations SHALL NOT require a graph.

#### Scenario: Temporary canonical override
- **WHEN** a script selects graph A, executes one explicitly graph-B command, then runs an unprefixed command
- **THEN** the explicitly scoped command SHALL operate on B and the final command on A

#### Scenario: Missing graph
- **WHEN** a new MCP request executes a graph-scoped command without a graph argument, use directive, canonical prefix or configured instance default
- **THEN** it SHALL fail with graph_required without mutating any graph

#### Scenario: Configured default and request isolation
- **WHEN** the default is A, one request uses B or overrides with C, and the next request has no explicit graph
- **THEN** the next request SHALL use A, and the prior request SHALL NOT change A unintentionally

#### Scenario: Env-only default
- **WHEN** KG_DEFAULT_GRAPH is A and there is no .kg.toml
- **THEN** graphless reads SHALL use A

#### Scenario: No fallback on missing selection
- **WHEN** an explicit or configured selected graph does not exist and a graph-scoped read or write is requested
- **THEN** the operation SHALL report not_found and SHALL NOT use or mutate any other graph

#### Scenario: Server configuration priority
- **WHEN** --graph, KG_DEFAULT_GRAPH, and a nearest project config default_graph are set in any combination
- **THEN** the instance default SHALL be --graph if provided, else KG_DEFAULT_GRAPH, else the nearest config value

#### Scenario: Invalid configured selection
- **WHEN** a configured default is blank, invalid, or from an unreadable or malformed consulted config
- **THEN** server startup SHALL fail without fallback to another graph

#### Scenario: Global operation
- **WHEN** a global graph list or create operation runs with or without an instance default
- **THEN** its global semantics SHALL be unchanged
