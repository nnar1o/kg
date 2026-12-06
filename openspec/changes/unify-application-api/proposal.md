## Why

CLI and MCP share some execution through string-rendering functions, but parsing, dispatch and errors are duplicated in a large MCP binary. Typed execution eliminates coupling between presentation and behavior, especially as the feedback subsystem is removed.

## What Changes

- Shared typed command and result boundary for CLI and MCP; migrate core commands first and move remaining dispatch through it without changing behavior.
- Stable typed error categories and commit status/warnings; separate rendering from execution.
- Preserve SCL, explicit graph scope, canonical fallback, strict and best_effort semantics, three-tool MCP and current CLI output where not explicitly changed.

## Capabilities

### New Capabilities
- `application-contract`: shared execution, deterministic structured results and consistent errors.

### Modified Capabilities
- None.

## Impact

src/lib.rs, src/cli.rs, src/scl.rs, src/app/*, src/bin/kg-mcp.rs, output.rs and tests. No replacement CLI language, HTTP service, SDK or feature additions.

Depends on: harden-graph-persistence.
