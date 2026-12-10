# Track real-world KG usage with a local read-only report

## Why

The complete supplied report already has a local build_db.py, q.py and derived kg_usage.db with v_kg, v_session_kg, v_errors and v_kg_first. A/B benchmark measures controlled effectiveness but cannot replace longitudinal real-client usage. Reuse the existing local analysis workflow rather than adding production telemetry or scraping private chat content. The actual scripts, view definitions and raw database were not provided to the planning agent; their schema and exact historical classifications are unverified.

## What Changes

- Inspect actual derived view definitions if user-provided; otherwise document NOT_VERIFIED and freeze synthetic four-view SQLite fixture and mapping with independent expected counts before implementation.
- Implement read-only validated schema mapping, UTC windowing and deterministic aggregated call/status/tool/error/output metrics; fail closed on missing required columns and report optional metrics as unavailable.
- Implement retry, KG-first and cross-session committed-ID reuse metrics with exact denominators, missing-data handling, privacy and descriptive version/month comparisons; write deterministic JSON and Markdown.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `release-verification`: see the normative delta.

## Impact

New tools/usage-analysis/ with standalone Python 3 standard-library report and synthetic tests; docs/usage-analysis.md; .gitignore only if needed for local output. Parallel with sprint-017-story-agent-effectiveness-benchmark; no new Taskfile task, no Rust runtime changes, no automatic scheduling/network/provider calls, no upload or commit of real logs. The existing external build_db.py/q.py stay external and authoritative for derived DB generation.
