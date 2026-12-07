# Agent workflow acceptance fixtures

These fixtures are consumed only by offline tests. All paths are resolved
through temporary workspaces; no test reads the user's real `$HOME` or a
project graph.

- `legacy-fridge.json` — JSON graph with schema version 1, retired feedback
  metadata on nodes and edges, a generated record, and a note. Used to prove
  that legacy knowledge survives read, explicit edit, export and reload.
- `quality-graph.json` — small deterministic graph used for the review
  workflow (one node intentionally has no description and no facts).
- `golden.json` — fixed retrieval queries with expected node IDs. The release
  gate asserts the exact metric values for this file and fails when it is
  missing, empty, or evaluates zero positive cases.

Fixture rules:

1. Keep IDs, aliases, dates and expected results stable.
2. Do not add wall-clock assertions to fixture tests.
3. A changed expectation requires a documented rationale in the change
   report; never edit expected IDs just to make a gate pass.
