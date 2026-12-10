# Measure real agent effectiveness with paired KG/no-KG runs

## Why

The supplied OpenCode session summary is observational: successful calls are not proof of useful results and it has no identical-task control; the updated report identifies real host/general memory reuse and write/interface friction. Existing offline KG gates measure retrieval and scripted workflows, not real agent task correctness, tokens or elapsed time. The missing experiment must be external test tooling, not a production feature.

## What Changes

- Add an opt-in external benchmark harness with reproducible isolated workspaces, task fixtures, objective grading, provider usage capture and reports.
- Compare the same model on the same project, host/general memory, cross-session and no-memory tasks without KG and with the candidate; optionally compare the original KG as a third arm.
- Keep CI deterministic using mock runner/log fixtures, distinguish offline infrastructure readiness from measured live benefit, and never ship private logs or call providers in KG runtime.

## Capabilities

### New Capabilities

None. This change extends existing capabilities.

### Modified Capabilities

- `release-verification`: Paired external agent effectiveness evaluation.

## Impact

New tests/agent-effectiveness/ directory (Python 3 standard library harness, fixtures and unit tests), docs/agent-effectiveness.md and one Taskfile task if useful (specified below). Existing tests/agent_workflows.rs, context_size and retrieval gates remain. Depends on sprint 016. No runtime edits.

## Delivery

Follow the dependency order and shared completion gate in openspec/README.md. Planning only: no runtime implementation, release tag or publication in this change's creation.
