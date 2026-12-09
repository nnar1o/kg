## Why

Audit of master e0c0ae2 found actual data loss in serialize_kg (generated nodes omit supported metadata), unsafe alias writes, a snapshot/index race, implicit legacy rewrites before schema validation, and CI compilation failures on Windows. The current legacy migration tests do not assert full semantic preservation. Fix these before new feature work.

## What Changes

- Restore lossless round-trip of all supported fields, including legacy generated records; retired scan/feedback controls stay removed.
- Make primary path identity, read snapshots and validated writes consistent; verify BM25 cache identity against the effective normalization configuration.
- Require explicit migration/repair for destructive or format-changing operations; make normal reads non-destructive.
- Produce structured storage commit outcomes and retain pre-existing knowledge on failures.
- Repair the two known Windows test compilation errors as preflight; do not bypass the matrix.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `deterministic-core`: strengthen the existing contract for this sprint.
- `safe-persistence`: strengthen the existing contract for this sprint.

## Impact

See design.md for production and test paths. No scanner, feedback, FUSE, SDK, embedded LLM or unrelated feature work. Depends on: archived baseline 1–6.
