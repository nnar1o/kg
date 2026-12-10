## ADDED Requirements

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
