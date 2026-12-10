## ADDED Requirements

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
