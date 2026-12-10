## ADDED Requirements

### Requirement: High-precision agent retrieval
The shared search system SHALL offer a deterministic agent match mode prioritizing exact canonical ID, exact whole normalized name/alias, then direct ALL term-group coverage, with stable within-tier ordering. Canonical IDs and technical atoms SHALL use existing exact normalization and literal discrimination. Agent mode SHALL NOT include neighbor-only, weak partial, or no-term matches and SHALL NOT silently fall back to ranked mode. Scores SHALL remain truthful and independent of the match tier. Ordinary ranked defaults and explicit match modes SHALL remain compatible.

#### Scenario: Exact technical identity
- **WHEN** a query identifies a canonical ID or external ticket identifier and near-matching numeric identifiers exist
- **THEN** exact identity/direct technical matches SHALL qualify and near identifiers alone SHALL NOT qualify

#### Scenario: Direct evidence
- **WHEN** a query's required term groups occur across a node's fields or attached notes but another node matches only through neighbors or partially
- **THEN** only direct qualifying candidates SHALL be returned

#### Scenario: Unrelated query
- **WHEN** no visible node directly satisfies the agent predicate and no exact identity exists
- **THEN** the search SHALL succeed with no hits and SHALL NOT widen automatically

#### Scenario: Frozen agent corpus
- **WHEN** the independently frozen adversarial agent corpus is evaluated
- **THEN** the new profile SHALL satisfy the documented positive, exact-identity, negative, returned-precision and multi-relevant recall gates while the old ranked gates remain satisfied
