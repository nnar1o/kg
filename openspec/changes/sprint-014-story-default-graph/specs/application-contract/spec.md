## MODIFIED Requirements

### Requirement: Explicit graph scope
Graph-scoped MCP operations SHALL resolve one graph from explicit per-command scope, the current script's use directive, explicit request graph, or an immutable configured instance default, in that descending priority order. Scope SHALL NOT leak across requests. Server configuration SHALL resolve --graph before KG_DEFAULT_GRAPH before the nearest project config's default_graph; an env-only configuration SHALL work without a project config. A provided invalid or missing selected graph SHALL NOT cause fallback to a different graph. Global operations SHALL NOT require a graph.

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

#### Scenario: Global operation
- **WHEN** a global graph list or create operation runs with or without an instance default
- **THEN** its global semantics SHALL be unchanged
