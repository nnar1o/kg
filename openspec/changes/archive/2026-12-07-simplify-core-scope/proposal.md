## Why

KG 0.3.0 contains a filesystem/code scanner and an MCP feedback-learning subsystem that are no longer part of the product. They increase context, mutable state, dependencies and maintenance cost. Historical plans also claim unsupported features and conflict with current interfaces.

## What Changes

- **BREAKING** Remove filesystem auto-update, automatic source/document symbol generation, scanner options and Tree-sitter dependencies.
- **BREAKING** Remove feedback commands, flags, MCP feedback protocol/state/prompts, feedback metadata, feedback-based scoring and associated reporting/config.
- Preserve explicit imports, notes/facts/relations, deterministic retrieval (including explicit importance), access diagnostics, temporal history, existing storage and three MCP tools.
- Keep old graphs readable; do not automatically delete generated nodes, their relations, annotations or sources.
- Make README, CLI/MCP/SCL/KQL references, skill, examples and active roadmap reflect supported behavior. FUSE and Python/TypeScript SDK remain excluded.

## Capabilities

### New Capabilities
- `deterministic-core`: explicit knowledge management, stateless deterministic search, backward-readable graph files and an accurate supported interface.

### Modified Capabilities
- None (first OpenSpec baseline).

## Impact

Rust modules, Cargo dependencies, serialized fields, CLI/SCL/MCP contracts, tests, examples and docs. Removal is intentionally not backward compatible for deleted commands; existing knowledge is preserved. No storage redesign, embeddings, new UI, or new features.

Depends on: none.
