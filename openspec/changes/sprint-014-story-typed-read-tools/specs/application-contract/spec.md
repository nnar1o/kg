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
