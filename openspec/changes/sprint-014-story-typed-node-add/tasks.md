# Tasks

## 1. Implementation and verification (TDD)

- [x] 1.1 Add failing real stdio tests for required/invalid fields, literal values, graph routing, source/fact/alias round trip and error hints.
- [x] 1.2 Extract/reuse typed application dispatch and implement typed creation adapter with shared scope, validation, locking and commit path; register kg_node_add.
- [x] 1.3 Compare persisted data against canonical CLI create with fixed dates; assert duplicate conflict, no wrong-target writes and graph fingerprints.
- [x] 1.4 Verify existing fault/concurrency seams, actual commit/warning/uncertainty propagation and independent-session retrieval; never retry uncertain commit.
- [x] 1.5 Document exact typed argument/response examples and legacy note add, coordinate exact six-tool inventory; run focused and full roadmap gate. (This change registers the 4th tool; final six-tool enumeration — kg, kg_help, kg_schema, kg_find, kg_get, kg_node_add — is asserted by the typed-read owner after it merges, per its design.)
