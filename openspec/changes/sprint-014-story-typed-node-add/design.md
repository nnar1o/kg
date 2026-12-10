# Design: Restore typed node creation for durable memory

Baseline: master c3149a5 (2026-12-10); planning only.

## Arguments and behavior

kg_node_add accepts typed JSON:
- graph?: string (shared immutable default or explicit override)
- required id, type, name, description, domain_area, provenance (U/D/A per existing schema), sources (nonempty string array with nonblank source references).
- optional confidence (finite 0..1, default 0.8), importance (finite 0..1, default 0.5), created_at (default current UTC), valid_from, valid_to, facts and aliases (string arrays, default empty).
Validate required fields, types, arrays, dates, ranges and unknown fields before mutation. Existing validation/normalization authoritative; explicit date tests fixed. No invented source, type inference, upsert or provenance rewrite. Map type -> AddNodeArgs.node_type, facts -> fact, aliases -> alias, sources -> source. Quotes, spaces, semicolons and newlines are literal data; never script/shell parsing. Old kg writes keep current defaults and grammar.

Construct typed Cli/Command::Graph/NodeCommand::Add(AddNodeArgs) and extract smallest typed execution wrapper from src/lib.rs execute_application if needed (run_typed already delegates after parsing). Reuse actual graph resolution, per-graph lock, migration, validation, NodeCommand::Add, commit_with_event and optional event logging; no direct storage manipulation or duplicated writer. Keep existing server exec_lock; no changes to legacy CLI/SCL behavior. Use shared graph hints; missing explicit graph no fallback.

Success native result {status:"ok",graph,id,operation:"node.add",commit:{status:"committed",...},warnings:[...]} uses actual normalized ID and commit. Error {status:"error",graph?,error:{code,message,...},commit?:{status:"not_committed"|"durability_uncertain",...}}; reuse typed categories including durability_uncertain and coded warnings. Precommit failures/duplicates report not_committed, uncertainty is not success and never auto-retry. No node-content echo or graph dump. Text and native result share typed DTO; no cap may hide mutation receipt. Duplicate is conflict, no implicit merge. On known existing node use kg node modify / note add; no additional write tools without evidence. Document new schema is not historical compatibility claim.

Test real stdio with project and host graphs, metadata-complete Unicode/multiword/script-looking fields, fixed dates and canonical CLI parity; invalid fields/range/source/ID/type, duplicate and graph_required/not_found, default and explicit routing; assert wrong-target and failed graph bytes unchanged. Use persistence_hardening fault/concurrency seams for precommit failure, warnings and uncertain durability, no retry; concurrent same-ID add exactly one commit/one conflict. Start independent MCP process and retrieve node/fact from intended graph. Document one-call create and subsequent get, existing note add for attached notes; no mandatory schema/help for standard types.
