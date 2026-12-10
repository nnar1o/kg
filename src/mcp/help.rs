//! MCP help and SCL cheat-sheet text.

/// Every help domain accepted by `kg_help`.
pub const HELP_DOMAINS: &[&str] = &[
    "node", "edge", "graph", "schema", "kql", "batch", "script", "all",
];

/// One concise synopsis per domain, derived from the same domain list as the
/// full manual. `None` means the domain is unknown.
pub fn help_synopsis(domain: &str) -> Option<String> {
    let synopsis = match domain {
        "node" => {
            "Node operations: find <query>, get <id>, add <id> --name \"Name\", modify <id>, remove <id>. IDs are <type>:snake_case, e.g. concept:fridge."
        }
        "edge" => {
            "Edge operations: connect <src> <REL> <dst>, disconnect <src> <REL> <dst>. Relations include HAS, USES, STORED_IN, TRIGGERS."
        }
        "graph" => {
            "Graph operations: kg graph create <name>, stats, check, audit, quality, gap-summary."
        }
        "schema" => {
            "Schema: call kg_schema for live node types, relations, ID prefixes and section summaries; kg_schema section=\"edge_rules\" returns the edge-rule matrix."
        }
        "kql" => {
            "KQL: kg <graph> kql \"MATCH (n:Concept) WHERE n.importance > 0.8 RETURN n\". Supports nodes, edges, notes, neighbours and paths."
        }
        "batch" => {
            "Batch: node add-batch <json> or edge add-batch <json>; modes atomic (default) or best_effort."
        }
        "script" => {
            "Scripts: commands separated by ';' or newlines, '#' comments. Modes best_effort (default) or strict; prefer the top-level graph argument."
        }
        "all" => {
            "Domains: node (find/get/add/modify/remove), edge (connect/disconnect), graph (create/stats/check), schema, kql, batch, script. Start with find \"<query>\" or get <id>."
        }
        _ => return None,
    };
    Some(synopsis.to_owned())
}

pub fn scl_cheat_sheet() -> String {
    let mut s = String::new();
    s.push_str("# SCL — Simple Command Language (verb-first, short English)\n");
    s.push_str("# Use natural short commands. For MCP, prefer the top-level `graph` argument; `use <graph>` also sets it for the rest of the script.\n\n");
    s.push_str("## Core verbs\n");
    s.push_str("  find <query>                    search nodes by text\n");
    s.push_str("  get <id>                         fetch one node by id\n");
    s.push_str(
        "  add <id> --name \"Name\"           create a node (type inferred from id prefix)\n",
    );
    s.push_str("  modify <id> --name \"New\"         update node fields\n");
    s.push_str("  remove <id>                      delete a node\n");
    s.push_str("  connect <src> <REL> <dst>        create an edge (alias: add edge)\n");
    s.push_str("  disconnect <src> <REL> <dst>    delete an edge (alias: remove edge)\n");
    s.push_str("  list nodes|edges|types|relations|graphs\n");
    s.push_str("  stats                             show graph statistics\n");
    s.push_str("  help [verb]                       get help for a verb or all\n");
    s.push_str("  use <graph>                       switch active graph\n");
    s.push_str("  strict                            disable defaults for following lines\n");
    s.push('\n');
    s.push_str("## Quick examples\n");
    s.push_str("  find compressor\n");
    s.push_str("  find \"defrost cycle\"\n");
    s.push_str("  get concept:fridge\n");
    s.push_str("  add concept:smart_fridge --name \"Smart Fridge\" --description \"Connected refrigerator\"\n");
    s.push_str("  modify concept:smart_fridge --importance 0.9\n");
    s.push_str("  remove concept:old_idea\n");
    s.push_str("  connect process:compressor_control TRIGGERS process:auto_defrost\n");
    s.push_str("  disconnect process:compressor_control TRIGGERS process:auto_defrost\n");
    s.push_str("  list nodes\n");
    s.push_str("  stats\n");
    s.push_str("  use fridge\n");
    s.push('\n');
    s.push_str("## IDs\n");
    s.push_str("  Format: <type>:snake_case   e.g. concept:fridge, bug:door_seal\n");
    s.push('\n');
    s.push_str("## Relations\n");
    s.push_str("  HAS USES STORED_IN TRIGGERS CREATED_BY AFFECTED_BY\n");
    s.push_str("  AVAILABLE_IN DOCUMENTED_IN DEPENDS_ON TRANSITIONS\n");
    s.push_str("  DECIDED_BY GOVERNED_BY READS_FROM\n");
    s.push('\n');
    s.push_str("## Tips\n");
    s.push_str("  - Flags go after positional args. Quote multiword values.\n");
    s.push_str("  - Separate commands with ';' or newlines.\n");
    s.push_str("  - Lines starting with '#' are comments.\n");
    s.push_str("  - Canonical CLI syntax (kg <graph> node find ...) also works as fallback.\n");
    s
}

pub fn get_help(domain: &str) -> String {
    let header = |title: &str| format!("# {title}\n");
    let cmd = |s: &str| format!("  {s}");

    // For "all", prepend SCL cheat-sheet before domain help
    if domain == "all" {
        return format!(
            "{}\n---\n{}\n---\n{}\n---\n{}\n---\n{}\n---\n{}\n---\n{}\n---\n{}\n",
            scl_cheat_sheet(),
            get_help("node"),
            get_help("edge"),
            get_help("graph"),
            get_help("schema"),
            get_help("kql"),
            get_help("batch"),
            get_help("script"),
        );
    }

    match domain {
        "node" => format!(
            "{}{}{}{}{}{}{}",
            header("Node Operations"),
            "## Find\n  `find \"<query>\" [--full] [--output-size N] [--limit N]`\n\n  Example:\n    find \"compressor defrost\" --output-size 1200\n  Canonical: `kg <graph> node find \"<query>\" ...`\n\n",
            "## Get\n  `get <id> [--full] [--output-size N]`\n\n  Example:\n    get concept:fridge_energy_profile --full\n  Canonical: `kg <graph> node get <id> ...`\n\n",
            "## Add\n  `add <id> --name \"Name\" [--description ...] [--domain-area ...] [--provenance U|D|A] [--confidence 0.9] [--importance 0.8] [--created-at ...] [--fact ...] [--alias ...] [--source ...]`\n\n  Example:\n    add concept:smart_fridge --name \"Smart Fridge\" --description \"Connected refrigerator\" --domain-area kitchen_iot --provenance D --confidence 0.95 --importance 0.9 --fact \"Tracks items\" --source \"DOC /docs/fridge/manual.pdf ch1\"\n\n  Node types: Concept, Process, DataStore, Interface, Rule, Feature, Decision, Convention, Note, Bug\n  ID format: `type_code:snake_case`\n  Provenance: U=User, D=Documentation, A=AI deduction\n  Source formats: URL <url>, SVN <url>, SOURCECODE <path>, WIKI <url>, CONFLUENCE <url>, CONVERSATION <date>, GIT_COMMIT <repo> <sha>, PULL_REQUEST <url>, ISSUE <id>, DOC <path>, LOG <path>, OTHER <ref>\n  Canonical: `kg <graph> node add <id> --type <T> --name <N> ...`\n\n",
            "## Modify\n  `modify <id> [--name ...] [--description ...] [--domain-area ...] [--provenance ...] [--confidence ...] [--importance ...] [--fact ...] [--alias ...] [--source ...]`\n\n  Example:\n    modify concept:smart_fridge --importance 0.95 --fact \"New capability\"\n  Canonical: `kg <graph> node modify <id> ...`\n\n",
            "## Remove\n  `remove <id>`\n\n  Example:\n    remove concept:old_idea\n  Canonical: `kg <graph> node remove <id>`\n\n",
            "## Batch Add\n  `kg <graph> node add-batch <nodes-json> [--on-conflict skip] [--mode atomic|best_effort]`\n\n",
        ),
        "edge" => format!(
            "{}{}{}{}{}",
            header("Edge Operations"),
            "Relations: HAS, STORED_IN, TRIGGERS, CREATED_BY, AFFECTED_BY, AVAILABLE_IN, DOCUMENTED_IN, DEPENDS_ON, TRANSITIONS, DECIDED_BY, GOVERNED_BY, USES, READS_FROM\n\n",
            "## Connect (Add)\n  `connect <source_id> <relation> <target_id> [--detail \"...\"]`\n  Alias: `add edge <source_id> <relation> <target_id>`\n\n  Example:\n    connect process:compressor_control TRIGGERS process:auto_defrost --detail \"Triggered after runtime threshold\"\n  Canonical: `kg <graph> edge add <source_id> <relation> <target_id> ...`\n\n",
            "## Batch Add\n  `kg <graph> edge add-batch <edges-json> [--dry-run] [--mode atomic|best_effort]`\n\n  Use --dry-run to validate without writing.\n\n",
            "## Disconnect (Remove)\n  `disconnect <source_id> <relation> <target_id>`\n  Alias: `remove edge <source_id> <relation> <target_id>`\n\n  Example:\n    disconnect process:compressor_control TRIGGERS process:auto_defrost\n  Canonical: `kg <graph> edge remove <source_id> <relation> <target_id>`\n\n",
        ),
        "graph" => format!(
            "{}{}{}{}{}{}{}",
            header("Graph Management"),
            "## Create\n  `kg graph create <name>`\n\n  Example:\n    kg graph create my_project\n\n",
            "## Stats\n  `stats [--by-type] [--by-relation] [--include-features] [--show-sources]`\n\n  Example:\n    stats --by-type\n  Canonical: `kg <graph> stats ...`\n\n",
            "## Check\n  `kg <graph> check [--deep] [--errors-only] [--warnings-only] [--base-dir ...]`\n\n  Example:\n    kg fridge check --deep\n\n",
            "## Audit\n  `kg <graph> audit [--deep] [--errors-only]`\n\n  Example:\n    kg fridge audit --deep\n\n",
            "## Quality\n  `kg <graph> quality <cmd> [--type ...] [--limit N] [--include-features] [--threshold ...] [--relation ...] [--sort ...]`\n\n  Commands: missing-descriptions, missing-facts, edge-gaps, duplicates, review\n  `quality review --as-of <RFC3339 UTC> [--limit N] [--json]` aggregates validation, temporal and quality findings with evidence and suggested questions. It is read-only: apply confirmed fixes with normal CRUD/merge commands, then review again.\n\n",
            "## Gap Summary\n  `kg <graph> gap-summary [--limit N]`\n\n  Returns all quality gaps (missing descriptions, missing facts, edge gaps, duplicates) in one report.\n\n",
        ),
        "schema" => format!(
            "{}{}{}{}{}",
            header("Schema Reference"),
            "Call `kg_schema` to get live schema data.\n\n",
            "## Node Types\n  Concept, Process, DataStore, Interface, Rule, Feature, Decision, Convention, Note, Bug\n  Legacy generated types (G-prefix) remain readable as static data; they are not produced by current commands.\n\n",
            "## ID Format\n  `<type_code>:snake_case` — e.g., `concept:smart_fridge`, `process:monitor_temperature`\n\n",
            "## Edge Rules\n  Relations are validated against the schema above. Legacy G-prefixed generated relations remain readable as static data.\n\n",
        ),
        "kql" => format!(
            "{}{}",
            header("KQL Reference"),
            "KQL (Knowledge Query Language) for advanced graph queries.\n\n  `kg <graph> kql \"<query>\"`\n\n  Example:\n    kg fridge kql \"MATCH (n:Concept) WHERE n.importance > 0.8 RETURN n\"\n\n",
        ),
        "batch" => format!(
            "{}{}{}{}",
            header("Batch Operations"),
            "## Node Batch\n  `kg <graph> node add-batch <json-array> [--on-conflict skip] [--mode atomic|best_effort]`\n\n",
            "## Edge Batch\n  `kg <graph> edge add-batch <json-array> [--dry-run] [--mode atomic|best_effort]`\n\n",
            "Modes:\n  `atomic` (default) — all or nothing\n  `best_effort` — apply valid items, skip failures\n\n",
        ),
        "script" => format!(
            "{}{}{}{}{}{}{}{}{}",
            header("Script Syntax"),
            "Commands separated by `;` or newlines. Lines starting with `#` are comments.\n\n",
            "SCL (short verb-first) commands; for MCP, pass the graph separately as the top-level argument, e.g. `{ graph: \"my_graph\", script: \"find ...\" }`:\n",
            cmd("find \"query\"; get concept:fridge\n"),
            "\n",
            "Canonical CLI also works (the `kg ` prefix is stripped automatically):\n",
            cmd("<graph> node find \"query\"; <graph> node get <id>\n"),
            "\n",
            "Mode: `best_effort` (default) or `strict` (fail on first error).\n",
        ),
        _ => format!(
            "Unknown domain '{}'. Available: node, edge, graph, schema, kql, batch, script, all.\n\n{}",
            domain,
            get_help("all")
        ),
    }
}
