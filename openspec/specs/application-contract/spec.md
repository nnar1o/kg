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

### Requirement: Actionable MCP syntax and execution recovery
Recognized invalid SCL syntax SHALL produce a typed invalid_argument or appropriate existing validation category without canonical parser fallthrough. MCP SHALL preserve stable error codes and provide bounded machine-readable reasons and one applicable recovery action where known, distinguishing missing graph, missing node and invalid input. Legitimate no-match SHALL remain success. Recovery SHALL NOT guess a graph, execute a replacement command, or retry a mutation automatically.

#### Scenario: Recognized invalid flag
- **WHEN** a recognized short SCL command contains an invalid flag or malformed required argument
- **THEN** it SHALL report the actual syntax or validation error and a supported correction rather than treating arguments as graph names

#### Scenario: Valid canonical fallback
- **WHEN** a valid explicit canonical command names an existing graph
- **THEN** it SHALL retain its prior supported behavior, even if a historical report classified a similar command as legacy

#### Scenario: Missing target and no-match
- **WHEN** a graph or node is missing, or a valid search has no matches
- **THEN** the missing target SHALL have a typed not_found reason identifying its kind and the empty search SHALL remain successful

#### Scenario: Uncertain write
- **WHEN** a mutation has uncertain durability
- **THEN** its recovery action SHALL require inspection of commit outcome and SHALL NOT suggest blindly repeating the mutation

### Requirement: Typed MCP node creation
MCP SHALL expose kg_node_add as a typed create-only operation using shared application mutation and scope resolution. It SHALL preserve literal node data, validate explicit sources and return actual normalized ID, commit state and coded errors/warnings. It SHALL NOT construct scripts from fields, implicitly upsert, retry uncertain commits or mutate another graph.

#### Scenario: Durable literal knowledge
- **WHEN** an agent supplies valid metadata, multiword or Unicode facts and sources
- **THEN** the stored node SHALL match equivalent typed CLI create and SHALL be retrievable from another MCP session

#### Scenario: Duplicate or invalid node
- **WHEN** creation targets an existing ID or supplies invalid required fields
- **THEN** a coded error and not_committed SHALL be reported and existing graph bytes SHALL remain unchanged

#### Scenario: Cross-graph creation
- **WHEN** default is project and typed create explicitly targets host
- **THEN** only host SHALL receive the node and the next graphless request SHALL use project

#### Scenario: Uncertainty and warnings
- **WHEN** persistence reports durability_uncertain or a committed operation has derived-data warnings
- **THEN** the receipt SHALL preserve actual commit state and warnings without retry

### Requirement: Typed MCP read tools
MCP SHALL expose kg_find and kg_get as typed read-only tools in addition to the supported kg, kg_help and kg_schema. Typed reads SHALL share existing search/get semantics and graph resolution, and SHALL NOT interpret query or ID data as script commands. With equivalent explicit settings, typed reads and existing CLI SHALL produce equivalent semantic results. Native structured data and text SHALL derive from the same typed result.

#### Scenario: One-call search and get
- **WHEN** an agent calls kg_find with a query and then kg_get with a returned canonical ID against a configured graph
- **THEN** both SHALL succeed without graph selection, schema discovery or script syntax, and graph bytes SHALL remain unchanged

#### Scenario: No match versus failure
- **WHEN** a valid search has no matching nodes, and a separate get references a missing node
- **THEN** the search SHALL return a successful empty hit list and the get SHALL return a typed not_found error

#### Scenario: Literal query
- **WHEN** a query contains quotes, separators or strings resembling mutation commands
- **THEN** it SHALL be handled as literal search input and no command SHALL be executed from it

#### Scenario: Legacy compatibility
- **WHEN** an existing client calls kg, kg_help or kg_schema using its old contract
- **THEN** the existing command and result semantics SHALL remain supported

### Requirement: Short SCL multiword search ergonomics
Short SCL find/search SHALL accept an unquoted multiword query before flags as a single query, while preserving quoted query and canonical CLI independent multi-query semantics. Unknown flags or invalid syntax SHALL yield actionable errors rather than silently reinterpret commands.

#### Scenario: Unquoted multiword query
- **WHEN** a short SCL find command contains kernel 7.2 regression followed by a valid limit flag
- **THEN** it SHALL search the same single phrase as the quoted equivalent with that limit

#### Scenario: Canonical multi-query compatibility
- **WHEN** a canonical node find command contains two explicitly separate queries
- **THEN** each SHALL remain an independent query group

### Requirement: Consistent graph discovery and actionable scope recovery
Global CLI graph list, SCL list graphs and MCP graph resource SHALL derive selectable names and paths from one backend-aware read-only inventory. Inventory SHALL exclude non-graph entries, honor configured aliases and use actual resolution precedence. Missing scope SHALL return graph_required with bounded complete selectable name hints when available. Missing explicit graph SHALL NOT fall back.

#### Scenario: Repository artifacts
- **WHEN** a graph directory contains a valid graph, .git, README, arbitrary JSON and a same-suffix directory
- **THEN** only actual readable graphs SHALL be advertised

#### Scenario: Configured alias and duplicate names
- **WHEN** an alias points to a graph and multiple recognized roots contain the same logical name
- **THEN** inventory SHALL include the selectable alias and one entry per name at the selected path

#### Scenario: Missing scope
- **WHEN** no graph is selected and readable graphs exist
- **THEN** graph_required SHALL include up to five valid complete names within the documented byte budget without modifying graphs

#### Scenario: Inventory failure
- **WHEN** scope is missing and discovery fails
- **THEN** graph_required SHALL remain and unavailable discovery SHALL be reported without invented names

### Requirement: Bounded agent read budgets
Typed MCP find/get SHALL enforce a hard budget on UTF-8 bytes of the compact JSON-serialized complete tool result, including text and structured representations and excluding the JSON-RPC envelope. Find SHALL default to 1200 bytes and get to 3000 bytes; callers SHALL be able to request 512..16384 bytes.

#### Scenario: Oversized Unicode evidence
- **WHEN** a search or get contains long Unicode text and escaped characters
- **THEN** the complete result SHALL fit the budget, remain valid UTF-8 and JSON, and identify omitted or shortened fields

#### Scenario: Insufficient budget for mandatory identity
- **WHEN** the first eligible hit or requested node's required identity cannot fit the accepted budget
- **THEN** the response SHALL be a bounded coded error, not a successful empty search or truncated ID

#### Scenario: Budgeted page
- **WHEN** only a prefix of requested ranked hits fits
- **THEN** returned SHALL equal transmitted hits, total SHALL remain the eligible count, and next_offset SHALL advance by returned

### Requirement: Mirrored compact reads preserve identity
Text and structured data SHALL mirror the same compact DTO without legacy stdout duplication. Canonical IDs, counts, scores and status SHALL NOT be partially truncated.

#### Scenario: Text and native parity
- **WHEN** a client reads either the text content or the structured representation of a bounded read
- **THEN** both SHALL parse to the same DTO with complete canonical IDs, counts, scores and status

### Requirement: Legacy script responses stay compatible
Explicit legacy script responses SHALL remain compatible; the separate compact-script requirement defines their default presentation.

#### Scenario: Legacy script
- **WHEN** a legacy client requests response_mode:legacy for full detail or executes mutations using kg in legacy mode
- **THEN** legacy result fields and commit/error semantics SHALL remain intact

### Requirement: Compact legacy MCP responses and explicit expansion
The existing kg, kg_help and kg_schema SHALL default to compact responses with documented complete serialized result budgets. Explicit legacy response mode SHALL preserve previous result shapes and unrestricted detail. Compact presentation SHALL preserve operation semantics, coded errors and authoritative write receipts; it SHALL NOT hide or retry a commit. Mandatory receipt overflow SHALL be explicitly indicated.

#### Scenario: Large read
- **WHEN** a compact script returns a large subgraph, list or query
- **THEN** its complete read-only result SHALL fit the budget, limit typed read collections to the documented row cap and identify omissions without corrupting native JSON or inventing counts

#### Scenario: Read followed by write
- **WHEN** a script performs a large read and a committed, failed or uncertain write
- **THEN** optional read payload SHALL be packed or omitted while every authoritative write receipt and actual step outcome SHALL remain visible

#### Scenario: Mandatory overflow
- **WHEN** required receipts alone cannot fit the target
- **THEN** complete receipts SHALL be returned with budget_exceeded and no retry

#### Scenario: Reference calls
- **WHEN** kg_help or kg_schema is called without explicit legacy expansion
- **THEN** a compact synopsis or summary SHALL be returned with access to full live reference

#### Scenario: Legacy mode
- **WHEN** the caller explicitly selects legacy mode
- **THEN** previous result format and execution semantics SHALL remain available

### Requirement: Default agent search profile for typed reads
An omitted kg_find match SHALL use the shared agent mode and include ordinary Feature nodes unless explicitly disabled. Explicit ranked and other match modes SHALL remain available with their previous default visibility. The default CLI, TUI and legacy MCP behavior SHALL remain unchanged.

#### Scenario: Default agent profile and explicit recall
- **WHEN** kg_find is called without a match mode, then separately with explicit ranked and the original visibility settings
- **THEN** the first SHALL use the high-precision agent profile including ordinary Features, and the second SHALL preserve ranked semantics
