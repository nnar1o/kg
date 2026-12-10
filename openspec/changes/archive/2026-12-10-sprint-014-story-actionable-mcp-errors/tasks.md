# Tasks

## 1. Implementation and verification (TDD)

- [x] 1.1 Add failing SCL/MCP tests reproducing recognized invalid syntax fallthrough, missing fields, invalid flag/quotes, absent graph/node, reported unsupported forms and valid canonical fallback; assert zero unintended mutations.
- [x] 1.2 Separate recognized SCL errors from canonical fallback, validate command syntax before execution and add typed reason/recovery at originating boundary; integrate graph hints and typed read/write errors without changing stable codes or commit semantics.
- [x] 1.3 Test real stdio invalid params vs semantic errors, no-match success, canonical compatibility, one-step recovery, strict/best_effort and no uncertain-write retry; document kg_command migration without reintroducing it.
- [x] 1.4 Coordinate parser and DTO integration with sprint 014 siblings; run SCL/MCP/application/persistence tests and full roadmap gate; record exact evidence.
