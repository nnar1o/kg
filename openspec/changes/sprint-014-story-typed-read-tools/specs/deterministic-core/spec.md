## MODIFIED Requirements

### Requirement: Deterministic feedback-free retrieval
The system SHALL rank results from the current graph, query and explicit retrieval settings, including manually assigned importance; it SHALL NOT use historical feedback, usage-driven learning or feedback-induced metadata.

#### Scenario: Historical feedback has no influence
- **WHEN** two semantically identical graphs differ only in retired feedback metadata or log contents
- **THEN** the same query and settings SHALL produce identical ordered result IDs and scores

#### Scenario: Removed feedback protocol
- **WHEN** an MCP client lists tools or executes an ordinary find/get
- **THEN** exactly kg, kg_help, kg_schema, kg_find, kg_get and kg_node_add SHALL be exposed as tools and no feedback obligation or requires_feedback field SHALL be returned

#### Scenario: Removed feedback operation
- **WHEN** a client sends a former feedback command, line or option
- **THEN** it SHALL receive an error without changing the graph or its ranking state
