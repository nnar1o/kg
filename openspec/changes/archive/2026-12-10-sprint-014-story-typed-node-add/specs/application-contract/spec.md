## ADDED Requirements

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
