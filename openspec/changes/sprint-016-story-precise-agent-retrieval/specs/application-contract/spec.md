## ADDED Requirements

### Requirement: Default agent search profile for typed reads
An omitted kg_find match SHALL use the shared agent mode and include ordinary Feature nodes unless explicitly disabled. Explicit ranked and other match modes SHALL remain available with their previous default visibility. The default CLI, TUI and legacy MCP behavior SHALL remain unchanged.

#### Scenario: Default agent profile and explicit recall
- **WHEN** kg_find is called without a match mode, then separately with explicit ranked and the original visibility settings
- **THEN** the first SHALL use the high-precision agent profile including ordinary Features, and the second SHALL preserve ranked semantics
