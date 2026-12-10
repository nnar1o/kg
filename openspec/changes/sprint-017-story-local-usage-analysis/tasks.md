# Tasks

## 1. Implementation and verification (TDD)

- [ ] 1.1 Inspect actual derived view definitions if user-provided; otherwise document NOT_VERIFIED and freeze synthetic four-view SQLite fixture and mapping with independent expected counts before implementation.
- [ ] 1.2 Implement read-only validated schema mapping, UTC windowing and deterministic aggregated call/status/tool/error/output metrics; fail closed on missing required columns and report optional metrics as unavailable.
- [ ] 1.3 Implement retry, KG-first and cross-session committed-ID reuse metrics with exact denominators, missing-data handling, privacy and descriptive version/month comparisons; write deterministic JSON and Markdown.
- [ ] 1.4 Test schema mismatch, privacy, read-only input hash, unknowns, time boundaries, duplicates, retries, outliers, reuse and no-KG/subagent coverage; document exact local monthly workflow and missing real-schema evidence.
- [ ] 1.5 Run offline unit tests and shared roadmap gate; record actual evidence. If actual local DB is supplied and explicitly authorized, validate mapping against it read-only locally; otherwise mark real-input NOT_RUN. No real data committed or runtime telemetry.
