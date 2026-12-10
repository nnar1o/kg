# Tasks: Measure real agent effectiveness with paired KG/no-KG runs

## 1. Implementation and verification (TDD)

- [ ] 1.1 Freeze at least 15 synthetic cases, including host/general and no-memory categories and two multi-session durable reuse workflows and independent graders/oracles, ensure no-KG seed contains usable equivalent evidence and tests cover stale/absent graph context. Add manifest validation and fixture hash tests.
- [ ] 1.2 Define external adapter JSON protocol, implement isolated paired runner, seeded ordering, per-run timeout/failure handling, no-shell argv invocation, redaction, separate local artifacts; add fake adapter and unit tests before production harness logic.
- [ ] 1.3 Implement objective grader and aggregate JSON/Markdown report with paired metrics, denominators, null handling, incomplete pair detection, project/host/general/no-memory split, graph routing, committed writes, later reuse and help/schema/dump outliers, baseline optional arm and explicit LIVE_NOT_PROVEN/NOT_RUN status.
- [ ] 1.4 Provide documented concrete OpenCode adapter or supported external adapter recipe after verifying actual CLI and event contract; capture true token usage if exposed, otherwise mark missing with reason; never parse hidden reasoning. Add task bench:agent (offline mock) and dry-run/live examples.
- [ ] 1.5 Run offline harness unit tests and mock end-to-end for all cases; verify deterministic reports except measured timing/run IDs, failure injection, no cross-arm access and no private data in Git. Run existing retrieval/agent workflow gates and full roadmap gate.
- [ ] 1.6 If explicitly authorized and provider available, run live paired evaluation against same model/repeats, record actual usage and correctness results locally, report thresholds and limitations; otherwise mark live NOT_RUN with exact command and prerequisites. Record evidence, archive tooling only after offline verification.
