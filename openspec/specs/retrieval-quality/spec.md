# retrieval-quality Specification

## Purpose

Lexical retrieval has to be reproducible: one evaluation per query, the same
ordering and scores with or without a persisted index, quality metrics that
measure what they claim, and fixed fixtures plus benchmark commands that can be
re-run on another host. This capability defines those guarantees for find and
for the golden-set baseline.

## Requirements

### Requirement: Single-pass retrieval and stable order

The system SHALL evaluate each find query once and SHALL reuse that result for every output format and diagnostic. Equal scoring results SHALL have a stable canonical-ID tie break.

#### Scenario: Multi-query find
- **WHEN** a request contains two queries and requests JSON output with diagnostics
- **THEN** each query SHALL be evaluated once and logged/rendered counts SHALL agree

#### Scenario: Equivalent cached and uncached data
- **WHEN** the same graph and query are searched using a valid index or the uncached path
- **THEN** ordered results and scores SHALL be equivalent

### Requirement: Correct golden-set metrics

The system SHALL compute nDCG using ideal relevant count min(k, unique expected IDs), independent of how many results were returned.

#### Scenario: Incomplete retrieval
- **WHEN** k is 3, the expected set contains A and B, and the only returned result is A
- **THEN** nDCG SHALL be 1 divided by (1 + 1/log2(3)), not 1

### Requirement: Reproducible retrieval verification

The project SHALL maintain fixed golden fixtures, deterministic regression tests and reproducible benchmark commands for representative stored graphs.

#### Scenario: Candidate comparison
- **WHEN** retrieval code changes
- **THEN** quality metrics and measured performance SHALL be compared with the recorded baseline on equivalent fixtures, with material regressions explicitly reviewed

### Requirement: Explicit lexical match modes

The system SHALL offer opt-in ANY, ALL, PHRASE and EXACT-ID matching and explicit exclusions through the shared search request while preserving ordinary ranked query behavior by default. ALL SHALL require one match per original term group in direct node fields or attached notes; synonyms SHALL be alternatives, not extra required groups. Strict technical atoms and Unicode equality SHALL follow search-contract.md.

#### Scenario: Terms distributed across fields
- **WHEN** a query contains database and migration in ALL mode, one node has both terms across its fields or notes and another matches only database or a neighbor
- **THEN** only the directly qualifying node SHALL be eligible

#### Scenario: Numeric and phrase discrimination
- **WHEN** explicit matching searches HTTP 401 or a contiguous phrase and the graph also contains HTTP 403 and noncontiguous terms
- **THEN** numeric terms SHALL remain significant and PHRASE SHALL require contiguous tokens within one field

#### Scenario: Explicit exclusion and exact ID
- **WHEN** a client supplies a repeatable exclusion or EXACT-ID mode
- **THEN** excluded direct matches SHALL be absent and EXACT-ID SHALL return at most the normalized requested ID

### Requirement: Shared filtering and sorting

The system SHALL score and normalize before applying metadata and exclusion filters, then sort and page eligible rows deterministically. Metadata-only filters, sort, offset and limit SHALL NOT change retained scores. Counts SHALL distinguish pre-filter matches, filtered total, returned and rendered rows; independent query groups remain separate.

#### Scenario: Eligible result beyond unfiltered limit
- **WHEN** a matching node would be below the unfiltered top K but satisfies the requested filter
- **THEN** it SHALL be considered before applying the filtered limit

#### Scenario: Multiple independent queries
- **WHEN** a client requests multiple independent searches
- **THEN** each SHALL have its own ordered result group, counts and limit

#### Scenario: Filter and page without changing scores
- **WHEN** metadata filters, sort, offset or limit change for the same query, visibility and snapshot
- **THEN** retained hit scores SHALL stay identical and counts SHALL distinguish matches before filtering, total eligible and returned rows

### Requirement: Faithful score explanations

The system SHALL expose optional typed summary, explicit lexical/rule-only/exact-ID origin, original term-group coverage and bounded on-demand direct or neighbor evidence derived from the same search evaluation. It SHALL NOT represent scores as probabilities or add already-applied contributions twice.

#### Scenario: Explain Hybrid result
- **WHEN** an explanation is requested for a Hybrid hit
- **THEN** the report SHALL identify actual BM25 and fuzzy contributions, effective weights, importance and applied authority, and SHALL NOT claim a vector contribution

#### Scenario: Explanation parity
- **WHEN** the same snapshot and query are evaluated with and without explanations
- **THEN** scores, ordered IDs and counts SHALL match and the explanation SHALL identify only actual evidence with safe text boundaries

#### Scenario: Rule-only and exact ID
- **WHEN** a strict predicate accepts a node without positive lexical raw relevance, or EXACT-ID selects a node
- **THEN** the result SHALL distinguish rule_only (normalized relevance zero) or exact_id (explicit rule score) from lexical scoring and SHALL NOT fabricate lexical component values

#### Scenario: Selected hit explanation
- **WHEN** a client requests detailed evidence for a returned summary hit on its original snapshot
- **THEN** the session SHALL produce bounded evidence without reranking, and a request referring to a different snapshot SHALL fail

### Requirement: Reusable snapshot retrieval context

The system SHALL reuse graph lookup and adjacency context across queries in one request and avoid repeated full-graph scans for candidate ID lookup while preserving deterministic scoring and output.

#### Scenario: Multiple queries in a snapshot
- **WHEN** one request executes multiple find queries against one loaded graph
- **THEN** graph context SHALL be constructed once and each query SHALL be scored once

### Requirement: Measured performance improvement

The project SHALL compare indexed, uncached and rendered retrieval plus real CLI/MCP latency on identical fixed workloads and host before and after performance changes, without weakening relevance or persistence invariants.

#### Scenario: Optimization regression
- **WHEN** a candidate changes ranking or breaches the documented performance regression budget
- **THEN** the candidate SHALL NOT be declared verified without correction or explicit reviewed acceptance of the deviation

### Requirement: Snapshot-scoped reusable search session

A read-only search session SHALL reuse one immutable snapshot's lookup context and verified BM25 index across successive queries without repeated index construction or unbounded caches.

#### Scenario: Repeated interactive search
- **WHEN** ten queries are evaluated against one session with changing modes and filters
- **THEN** snapshot context SHALL be constructed once and the BM25 index SHALL be built at most once if needed

#### Scenario: Reload after external edit
- **WHEN** a new snapshot replaces the old one after an external writer changes the graph
- **THEN** subsequent evaluations SHALL use the new snapshot and its matching index and SHALL NOT combine old and new graph data

### Requirement: Bounded diagnostic work

A search session SHALL retain compact page results and generate selected-hit evidence without scoring the query again or scanning the whole graph. The project SHALL measure summary, full and selected-hit explanation overhead separately from query latency.

#### Scenario: Inspect returned hit
- **WHEN** a client inspects a hit from an already evaluated page on the same snapshot
- **THEN** explanation SHALL NOT increment the search evaluation counter

### Requirement: Representative offline memory evaluation

The project SHALL maintain fixed task-oriented corpora for architecture, debugging and decisions with independently specified expected evidence, positive, negative and multi-relevant cases, and reproducible per-mode retrieval metrics.

#### Scenario: Invalid corpus
- **WHEN** a required corpus is missing, a positive expectation references a missing node or minimum coverage is not met
- **THEN** the evaluation gate SHALL fail

#### Scenario: Context cost
- **WHEN** compact and full CLI/MCP outputs are compared for the same query
- **THEN** the report SHALL record actual output bytes and relevant evidence coverage and SHALL distinguish byte counts from measured token counts

### Requirement: Frozen oracle and quality thresholds

Expected IDs and category coverage SHALL be fixed before tuning, with documented quality thresholds and negative-case checks enforced in offline tests.

#### Scenario: Ranking quality regresses
- **WHEN** a candidate fails a required quality threshold or changes expected answers solely to make the gate pass
- **THEN** the change SHALL NOT be declared verified

### Requirement: Explicit search regression corpus

The project SHALL maintain an independently frozen explicit-search corpus covering at least the shared search-contract.md oracle, technical and Unicode tokens, term groups, phrases, numbers, exclusions, exact IDs, metadata filters, paging, ordering and explanations in addition to ranked relevance metrics.

#### Scenario: Numeric and filtered false positives
- **WHEN** the explicit corpus evaluates all lexical algorithms with fixed expected eligible IDs
- **THEN** incorrect numeric matches, excluded IDs, neighbor-only ALL matches or pre-limit filtering failures SHALL fail the gate

### Requirement: Agent-facing context budget
The project SHALL measure complete typed MCP result bytes and relevant evidence coverage against fixed fixtures and corresponding legacy responses. It SHALL distinguish full wire bytes, serialized result bytes and measured model token usage. Compact packing SHALL preserve ordered identity before optional evidence and SHALL NOT evaluate a query again to fit a budget.

#### Scenario: Context comparison
- **WHEN** compact typed reads and legacy reads are evaluated against equivalent queries and graph snapshots
- **THEN** the gate SHALL verify hard caps, ordered identity preservation and conditional expected-ID coverage and report comparable size distributions without changing frozen expectations

### Requirement: Existing MCP context-cost regression gate
The project SHALL measure complete serialized results for default compact and explicit legacy script/help/schema calls on identical fixed fixtures. The gate SHALL verify hard read-only budgets, accurate omissions, mandatory write outcomes and explicit legacy compatibility. Serialized bytes SHALL NOT be represented as measured tokens.

#### Scenario: Dump and reference cost
- **WHEN** deterministic large graph dump and repeated help/schema calls are exercised in default and legacy modes
- **THEN** compact read budgets SHALL hold and the report SHALL record actual bytes, omissions and size comparisons

### Requirement: High-precision agent retrieval
The shared search SHALL offer a deterministic agent match mode ordering exact canonical ID, then exact whole normalized name/alias, then direct ALL coverage, with stable within-tier ordering. IDs and technical atoms SHALL use existing exact normalization and literal discrimination. Agent mode SHALL NOT include neighbor-only, weak partial, or no-term matches, nor fall back to ranked mode. Scores SHALL remain truthful and tier-independent; ranked defaults and explicit modes SHALL stay compatible.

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
