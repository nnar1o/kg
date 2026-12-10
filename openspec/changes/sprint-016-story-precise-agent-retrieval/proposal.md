# Introduce a deterministic high-precision agent search profile

## Why

The production report saw very broad candidate sets and irrelevant matches. A default limit of five already exists; lowering it does not fix candidate precision. Current SearchSession supports explicit strict match modes, technical atoms and direct/neighbor coverage. A conservative agent profile can exploit those rather than invent a new search algorithm or alter old ranked behavior.

## What Changes

- Introduce an explicit agent match mode in shared search and make it the default only for kg_find.
- Prefer exact identity and direct term-group coverage; do not return neighbor-only or weak partial matches by default.
- Freeze a new adversarial fixture corpus before tuning; preserve existing oracle and ranked CLI/TUI behavior.

## Capabilities

### New Capabilities

None. This change extends existing capabilities.

### Modified Capabilities

- `retrieval-quality`: High-precision agent retrieval.
- `application-contract`: Default agent search profile for typed reads.

## Impact

src/search/mod.rs, src/search/session.rs, src/search/terms.rs and shared search helpers, src/mcp/read.rs, src/cli.rs and TUI match enum consumers only if needed for exhaustive matching or explicit optional selection (no change to defaults); tests/search_contract.rs, tests/project_memory_gate.rs, new tests/agent_retrieval.rs and tests/fixtures/agent-retrieval/. Depends on sprint 015.

## Delivery

Follow the dependency order and shared completion gate in openspec/README.md. Planning only: no runtime implementation, release tag or publication in this change's creation.
