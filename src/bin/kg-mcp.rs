#![allow(clippy::explicit_counter_loop, clippy::items_after_test_module)]

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt,
    handler::server::{
        router::{prompt::PromptRouter, tool::ToolRouter},
        wrapper::Parameters,
    },
    model::*,
    prompt, prompt_handler, prompt_router,
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Deserialize, JsonSchema)]
struct KgScriptArgs {
    #[schemars(
        description = "SCL commands (short, verb-first English). One or more lines separated by ';' or newlines.\n\n\
        find <query>                    search nodes by text\n\
        get <id>                         fetch one node by id\n\
        add <id> --name \"Name\"           create a node (type from id prefix)\n\
        modify <id> --field value       update node fields\n\
        remove <id>                      delete a node\n\
        connect <src> <REL> <dst>       create an edge (alias: add edge)\n\
        disconnect <src> <REL> <dst>   delete an edge (alias: remove edge)\n\
        list nodes|edges|types|relations|graphs\n\
        stats                             show graph statistics\n\
        help [verb]                       get help for a verb or all\n\
        use <graph>                       switch active graph\n\
        strict                            disable defaults for following lines\n\n\
        IDs: <type>:snake_case   e.g. concept:fridge, bug:door_seal\n\
        Relations: HAS USES STORED_IN TRIGGERS CREATED_BY AFFECTED_BY\n\
                   AVAILABLE_IN DOCUMENTED_IN DEPENDS_ON TRANSITIONS\n\
                   DECIDED_BY GOVERNED_BY READS_FROM\n\
        Flags after positional args. Quote multiword values.\n\
        Lines starting with '#' are comments.\n\n\
        Fallback: canonical CLI syntax (kg <graph> node find ...) also works."
    )]
    script: String,
    #[serde(default)]
    #[schemars(
        description = "Optional graph name used as the active graph for the entire script. Supply this for graph-scoped commands unless the script uses `use <graph>`; canonical commands may include the graph explicitly."
    )]
    graph: Option<String>,
    /// best_effort (default) or strict
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    #[schemars(description = "Enable per-request debug output")]
    debug: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EmptyArgs {}

#[derive(Debug, Deserialize, JsonSchema)]
struct KgHelpArgs {
    #[schemars(description = "Help domain: node, edge, graph, schema, kql, batch, script, all")]
    domain: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct NodeFindArgs {
    graph: String,
    queries: Vec<String>,
    options_terminated: bool,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    output_size: Option<usize>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    debug: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct NodeGetArgs {
    graph: String,
    id: String,
    options_terminated: bool,
    #[serde(default)]
    output_size: Option<usize>,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    debug: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
struct KgPromptArgs {
    graph: String,
    goal: String,
}

fn scl_cheat_sheet() -> String {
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

fn get_help(domain: &str) -> String {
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

#[derive(Clone)]
struct KgMcpServer {
    cwd: PathBuf,
    exec_lock: Arc<Mutex<()>>,
    trace_counter: Arc<AtomicU64>,
    debug_from_env: bool,
    tool_router: ToolRouter<KgMcpServer>,
    prompt_router: PromptRouter<KgMcpServer>,
}

#[tool_router]
impl KgMcpServer {
    fn new(cwd: PathBuf) -> anyhow::Result<Self> {
        Ok(Self {
            cwd,
            exec_lock: Arc::new(Mutex::new(())),
            trace_counter: Arc::new(AtomicU64::new(0)),
            debug_from_env: env_flag_enabled("KG_MCP_DEBUG"),
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        })
    }

    fn run_kg(
        &self,
        os_args: Vec<OsString>,
        tool_name: &str,
        operation: &str,
        request_debug: bool,
    ) -> Result<String, McpError> {
        let trace_id = self.next_trace_id();
        let debug_enabled = self.debug_enabled(request_debug);
        let started_at = Instant::now();
        let raw_args: Vec<String> = os_args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        let redacted_args = redact_cli_args(&raw_args);
        let redacted_command = redacted_args.join(" ");

        // Skip exec_lock for read-only commands (Item 11)
        let _guard: Option<std::sync::MutexGuard<'_, ()>> = if is_read_only_tool(tool_name) {
            None
        } else {
            Some(self.exec_lock.lock().map_err(|_| {
                let mut data = json!({
                    "tool": tool_name,
                    "operation": operation,
                    "trace_id": trace_id,
                    "cli_command": redacted_command,
                    "reason": "previous command panicked",
                });
                if debug_enabled {
                    data["debug"] = json!({
                        "cwd": self.cwd.display().to_string(),
                        "cli_args": redacted_args,
                        "duration_ms": started_at.elapsed().as_millis(),
                    });
                }
                McpError::internal_error("kg command lock poisoned", Some(data))
            })?)
        };

        let cwd = self.cwd.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            kg::run_args_safe(os_args, &cwd)
        }));

        match result {
            Ok(Ok(rendered)) => Ok(rendered),
            Ok(Err(err)) => {
                let stderr = kg::format_error_chain(&err);
                let duration_ms = started_at.elapsed().as_millis();
                let (code, message, kind, exit_code) = classify_kg_error(&stderr);
                // Include first meaningful stderr line in error message (Item 5)
                let first_line = stderr
                    .lines()
                    .find(|l| !l.is_empty())
                    .unwrap_or("unknown error");
                let truncated = if first_line.len() > 120 {
                    format!("{}...", &first_line[..117])
                } else {
                    first_line.to_owned()
                };
                let detailed_message = format!("{} — {}", message, truncated);
                let mut data = json!({
                    "tool": tool_name,
                    "operation": operation,
                    "trace_id": trace_id,
                    "error_kind": kind,
                    "cli_command": redacted_command,
                    "exit_code": exit_code,
                    "stdout_tail": "",
                    "stderr_tail": last_lines(&stderr, 30),
                    "hint": error_hint(kind),
                });
                if debug_enabled {
                    data["debug"] = json!({
                        "cwd": self.cwd.display().to_string(),
                        "cli_args": redacted_args,
                        "duration_ms": duration_ms,
                        "raw_error": last_lines(&stderr, 80),
                    });
                }
                Err(McpError::new(code, detailed_message, Some(data)))
            }
            Err(payload) => {
                let panic = panic_payload_to_string(payload);
                let duration_ms = started_at.elapsed().as_millis();
                let mut data = json!({
                    "tool": tool_name,
                    "operation": operation,
                    "trace_id": trace_id,
                    "error_kind": "panic",
                    "cli_command": redacted_command,
                    "exit_code": 101,
                    "stdout_tail": "",
                    "stderr_tail": last_lines(&panic, 30),
                    "hint": "Inspect panic payload and stack trace in logs.",
                });
                if debug_enabled {
                    data["debug"] = json!({
                        "cwd": self.cwd.display().to_string(),
                        "cli_args": redacted_args,
                        "duration_ms": duration_ms,
                        "raw_error": panic,
                    });
                }
                Err(McpError::internal_error("kg command panicked", Some(data)))
            }
        }
    }

    fn execute_kg_for(
        &self,
        tool_name: &str,
        args: Vec<String>,
        request_debug: bool,
    ) -> Result<CallToolResult, McpError> {
        let operation = args
            .first()
            .map(|v| v.as_str())
            .unwrap_or("(empty command)")
            .to_owned();
        let mut os_args = Vec::with_capacity(args.len() + 1);
        os_args.push(OsString::from("kg"));
        os_args.extend(args.into_iter().map(OsString::from));

        let rendered = self.run_kg(os_args, tool_name, &operation, request_debug)?;

        let structured_content = if self.debug_enabled(request_debug) {
            Some(json!({
                "debug": {
                    "tool": tool_name,
                    "operation": operation,
                }
            }))
        } else {
            None
        };

        Ok(CallToolResult {
            content: vec![Content::text(rendered)],
            structured_content,
            is_error: Some(false),
            meta: None,
        })
    }

    fn debug_enabled(&self, request_debug: bool) -> bool {
        request_debug || self.debug_from_env
    }

    fn next_trace_id(&self) -> String {
        let seq = self.trace_counter.fetch_add(1, Ordering::Relaxed) + 1;
        format!("kgmcp-{}-{}", Self::now_ms(), to_base36(seq))
    }

    fn parse_mode(&self, mode: Option<String>) -> Result<String, McpError> {
        let mode = mode.unwrap_or_else(|| "best_effort".to_owned());
        if mode != "best_effort" && mode != "strict" {
            return Err(McpError::invalid_params(
                "invalid mode",
                Some(json!({
                    "expected": ["best_effort", "strict"],
                    "got": mode,
                })),
            ));
        }
        Ok(mode)
    }

    fn now_ms() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    }

    fn render_text_content(result: &CallToolResult) -> String {
        let mut out = String::new();
        for item in &result.content {
            if let Some(text) = item.as_text() {
                out.push_str(&text.text);
            }
        }
        out
    }

    fn handle_node_find(
        &self,
        args: NodeFindArgs,
        global_options: &[String],
        graph_options: &[String],
    ) -> Result<CallToolResult, McpError> {
        let mut cmd = vec![args.graph, "node".to_owned(), "find".to_owned()];
        if let Some(limit) = args.limit {
            cmd.push("--limit".to_owned());
            cmd.push(limit.to_string());
        }
        if let Some(output_size) = args.output_size {
            cmd.push("--output-size".to_owned());
            cmd.push(output_size.to_string());
        }
        if let Some(mode) = args.mode {
            cmd.push("--mode".to_owned());
            cmd.push(mode);
        }
        if args.full {
            cmd.push("--full".to_owned());
        }
        if args.options_terminated {
            cmd.push("--".to_owned());
        }
        cmd.extend(args.queries);

        let os_args = graph_cli_args(global_options, graph_options, cmd);
        let rendered = self.run_kg(os_args, "kg_node_find", "node find", args.debug)?;

        let total = parse_find_total_results(&rendered).unwrap_or(0);
        let mut candidate_ids = parse_find_candidate_ids(&rendered);
        if candidate_ids.len() > 25 {
            candidate_ids.truncate(25);
        }

        let mut output = rendered;
        if !output.ends_with('\n') {
            output.push('\n');
        }
        Ok(CallToolResult {
            content: vec![Content::text(output)],
            structured_content: Some(json!({
                "results": {
                    "total": total,
                    "candidates": candidate_ids,
                }
            })),
            is_error: Some(false),
            meta: None,
        })
    }

    fn handle_node_get(
        &self,
        args: NodeGetArgs,
        global_options: &[String],
        graph_options: &[String],
    ) -> Result<CallToolResult, McpError> {
        let mut cmd = vec![args.graph, "node".to_owned(), "get".to_owned()];
        if let Some(output_size) = args.output_size {
            cmd.push("--output-size".to_owned());
            cmd.push(output_size.to_string());
        }
        if args.full {
            cmd.push("--full".to_owned());
        }
        if args.options_terminated {
            cmd.push("--".to_owned());
        }
        cmd.push(args.id);

        let os_args = graph_cli_args(global_options, graph_options, cmd);
        let rendered = self.run_kg(os_args, "kg_node_get", "node get", args.debug)?;

        let mut output = rendered;
        if !output.ends_with('\n') {
            output.push('\n');
        }
        Ok(CallToolResult {
            content: vec![Content::text(output)],
            structured_content: Some(json!({
                "results": {
                    "total": 1,
                    "candidates": 1,
                }
            })),
            is_error: Some(false),
            meta: None,
        })
    }

    /// Appends a find result to the script output and step list.
    fn append_node_find_result(
        result: Result<CallToolResult, McpError>,
        command: &str,
        mode: &str,
        output: &mut String,
        steps: &mut Vec<Value>,
    ) -> Result<(), McpError> {
        match result {
            Ok(tool_result) => {
                let stdout = Self::render_text_content(&tool_result);
                push_command_step(output, steps, command, &stdout);
                Ok(())
            }
            Err(err) => {
                if mode == "strict" {
                    return Err(err);
                }
                let msg = err.to_string();
                output.push_str("> ");
                output.push_str(command);
                output.push('\n');
                output.push_str(&format!("ERROR: {msg}\n"));
                steps.push(json!({
                    "cmd": command,
                    "kind": "kg",
                    "ok": false,
                    "error": msg,
                }));
                Ok(())
            }
        }
    }

    fn append_node_get_result(
        result: Result<CallToolResult, McpError>,
        command: &str,
        mode: &str,
        output: &mut String,
        steps: &mut Vec<Value>,
    ) -> Result<(), McpError> {
        match result {
            Ok(tool_result) => {
                let stdout = Self::render_text_content(&tool_result);
                push_command_step(output, steps, command, &stdout);
                Ok(())
            }
            Err(err) => {
                if mode == "strict" {
                    return Err(err);
                }
                let msg = err.to_string();
                output.push_str("> ");
                output.push_str(command);
                output.push('\n');
                output.push_str(&format!("ERROR: {msg}\n"));
                steps.push(json!({
                    "cmd": command,
                    "kind": "kg",
                    "ok": false,
                    "error": msg,
                }));
                Ok(())
            }
        }
    }

    #[tool(
        name = "kg",
        description = "Run one or more kg commands. For graph-scoped SCL commands, supply the top-level `graph` argument or use `use <graph>`; canonical `kg <graph> ...` syntax is also supported. Use `kg_help <domain>` for usage."
    )]
    fn kg(&self, Parameters(args): Parameters<KgScriptArgs>) -> Result<CallToolResult, McpError> {
        let request_debug = args.debug;
        let mode = self.parse_mode(args.mode)?;
        let commands = kg::scl::split_script(&args.script);
        let mut selected_graph = args
            .graph
            .as_deref()
            .map(str::trim)
            .filter(|graph| !graph.is_empty())
            .map(str::to_owned);
        let mut scl_ctx = kg::scl::Ctx::new(selected_graph.clone().unwrap_or_default(), false);
        let mut output = String::new();
        let mut steps: Vec<serde_json::Value> = Vec::new();

        for raw in commands {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('#') {
                continue;
            }

            // ---- SCL dispatch: try parsing as SCL before falling through to CLI ----
            // Keep this context outside the loop so `use <graph>` follows SCL semantics.
            if trimmed == "strict" {
                scl_ctx.strict = true;
                output.push_str("> strict mode enabled for subsequent lines\n");
                steps.push(json!({ "cmd": trimmed, "kind": "scl_directive", "ok": true }));
                continue;
            }
            if let Some(graph_name) = trimmed.strip_prefix("use ") {
                let g = graph_name.trim();
                if !g.is_empty() && !g.contains(char::is_whitespace) {
                    scl_ctx.graph = g.to_owned();
                    selected_graph = Some(g.to_owned());
                    output.push_str(&format!("> using graph: {}\n", g));
                    steps.push(json!({ "cmd": trimmed, "kind": "scl_directive", "ok": true }));
                    continue;
                }
            }
            let mut scl_handled = false;
            let mut optimized_scl: Option<kg::scl::CanonicalLine> = None;
            match kg::scl::parse_line(trimmed, &scl_ctx) {
                Ok(Some(canonical)) => {
                    if scl_requires_graph(&canonical) && selected_graph.is_none() {
                        push_graph_required_error(&mode, trimmed, &mut output, &mut steps)?;
                        continue;
                    }
                    let is_optimized_scl = matches!(
                        &canonical,
                        kg::scl::CanonicalLine::NodeFind { .. }
                            | kg::scl::CanonicalLine::NodeGet { .. }
                    );
                    scl_handled = !is_optimized_scl;
                    match &canonical {
                        kg::scl::CanonicalLine::NodeFind { .. }
                        | kg::scl::CanonicalLine::NodeGet { .. } => {
                            optimized_scl = Some(canonical.clone());
                        }
                        kg::scl::CanonicalLine::Help { topic } => {
                            let help_text = match topic {
                                Some(t) if t == "scl" => scl_cheat_sheet(),
                                Some(t) => format!("{}\n\n{}", scl_cheat_sheet(), get_help(t)),
                                None => format!("{}\n\n{}", scl_cheat_sheet(), get_help("all")),
                            };
                            output.push_str(&help_text);
                            steps.push(json!({
                                "cmd": trimmed,
                                "kind": "scl_help",
                                "ok": true,
                            }));
                        }
                        kg::scl::CanonicalLine::ListTypes => {
                            let prefixes: Vec<String> = kg::TYPE_TO_PREFIX
                                .iter()
                                .map(|(t, p)| format!("  {} → {}", t, p))
                                .collect();
                            let text = format!(
                                "Valid node types:\n  {}\n\nType-to-prefix mapping:\n{}",
                                kg::VALID_TYPES.join(", "),
                                prefixes.join("\n"),
                            );
                            output.push_str(&text);
                            steps.push(
                                json!({ "cmd": trimmed, "kind": "scl_list_types", "ok": true }),
                            );
                        }
                        kg::scl::CanonicalLine::ListRelations => {
                            let rules: Vec<String> = kg::EDGE_TYPE_RULES
                                .iter()
                                .map(|(r, srcs, tgts)| {
                                    let s = if srcs.is_empty() {
                                        "any".to_string()
                                    } else {
                                        srcs.join(", ")
                                    };
                                    let t = if tgts.is_empty() {
                                        "any".to_string()
                                    } else {
                                        tgts.join(", ")
                                    };
                                    format!("  {}: {} → {}", r, s, t)
                                })
                                .collect();
                            let text = format!(
                                "Valid relations:\n  {}\n\nEdge type rules:\n{}",
                                kg::VALID_RELATIONS.join(", "),
                                rules.join("\n"),
                            );
                            output.push_str(&text);
                            steps.push(
                                json!({ "cmd": trimmed, "kind": "scl_list_relations", "ok": true }),
                            );
                        }
                        kg::scl::CanonicalLine::ListGraphs => {
                            let graph_root = kg::default_graph_root(&self.cwd);
                            let mut graphs: Vec<String> = Vec::new();
                            if let Ok(entries) = std::fs::read_dir(&graph_root) {
                                for entry in entries.flatten() {
                                    if let Some(name) =
                                        entry.path().file_stem().and_then(|s| s.to_str())
                                    {
                                        graphs.push(name.to_owned());
                                    }
                                }
                            }
                            graphs.sort();
                            let text = if graphs.is_empty() {
                                "No graphs found.".to_string()
                            } else {
                                format!("Available graphs:\n  {}", graphs.join("\n  "))
                            };
                            output.push_str(&text);
                            steps.push(
                                json!({ "cmd": trimmed, "kind": "scl_list_graphs", "ok": true }),
                            );
                        }
                        kg::scl::CanonicalLine::ListNodes => {
                            let text = "Use `find . --limit N` to search nodes, or `stats` for node type counts.\n\
                                        For a full list, use KQL: `MATCH (n) RETURN n`.";
                            output.push_str(text);
                            steps.push(
                                json!({ "cmd": trimmed, "kind": "scl_list_nodes", "ok": true }),
                            );
                        }
                        kg::scl::CanonicalLine::ListEdges => {
                            let text = "Use `stats` or KQL queries to explore edges.\n\
                                        For a full list, use KQL: `MATCH (n)-[r]->(m) RETURN r`.";
                            output.push_str(text);
                            steps.push(
                                json!({ "cmd": trimmed, "kind": "scl_list_edges", "ok": true }),
                            );
                        }
                        _ => {
                            // NodeFind/NodeGet/NodeAdd/NodeModify/NodeRemove/EdgeAdd/EdgeRemove/Stats
                            let os_args = canonical.to_args(&scl_ctx);
                            let args: Vec<String> = os_args
                                .iter()
                                .map(|os| os.to_string_lossy().to_string())
                                .collect();
                            match self.execute_kg_for("kg", args, request_debug) {
                                Ok(tool_result) => {
                                    let stdout = Self::render_text_content(&tool_result);
                                    push_command_step(&mut output, &mut steps, trimmed, &stdout);
                                }
                                Err(err) => {
                                    if mode == "strict" {
                                        return Err(err);
                                    }
                                    let msg = err.to_string();
                                    output.push_str("> ");
                                    output.push_str(trimmed);
                                    output.push('\n');
                                    output.push_str(&format!("ERROR: {msg}\n"));
                                    steps.push(json!({
                                        "cmd": trimmed,
                                        "kind": "kg",
                                        "ok": false,
                                        "error": msg,
                                    }));
                                }
                            }
                        }
                    }
                }
                Ok(None) => {
                    // Unknown verb → fall through to existing CLI path
                }
                Err(err) if err.category == kg::scl::category::UNKNOWN_VERB => {
                    // Unknown verb → fall through to existing CLI path
                }
                Err(err) => {
                    // Structured SCL error per spec §7
                    let error_json = json!({
                        "ok": false,
                        "error": err.category,
                        "message": err.message,
                        "input": err.input,
                        "expected_grammar": err.expected_grammar,
                        "fix_example": err.fix_example,
                        "canonical_equivalent": err.canonical_equivalent,
                    });
                    if mode == "strict" {
                        return Err(McpError::invalid_params("SCL error", Some(error_json)));
                    }
                    output.push_str("> ");
                    output.push_str(trimmed);
                    output.push('\n');
                    output.push_str(&format!("SCL ERROR: {}\n", err.message));
                    steps.push(json!({
                        "cmd": trimmed,
                        "kind": "scl",
                        "ok": false,
                        "scl_error": error_json,
                    }));
                }
            }
            if let Some(canonical) = optimized_scl {
                match canonical {
                    kg::scl::CanonicalLine::NodeFind {
                        query,
                        limit,
                        mode: find_mode,
                        full,
                        output_size,
                    } => {
                        let graph = scl_ctx.graph.clone();
                        let find_args = NodeFindArgs {
                            graph: graph.clone(),
                            queries: vec![query],
                            options_terminated: false,
                            limit,
                            output_size,
                            mode: find_mode,
                            full,
                            debug: request_debug,
                        };
                        let result = self.handle_node_find(find_args, &[], &[]);
                        Self::append_node_find_result(
                            result,
                            trimmed,
                            &mode,
                            &mut output,
                            &mut steps,
                        )?;
                    }
                    kg::scl::CanonicalLine::NodeGet {
                        id,
                        full,
                        output_size,
                    } => {
                        let graph = scl_ctx.graph.clone();
                        let get_args = NodeGetArgs {
                            graph,
                            id,
                            options_terminated: false,
                            output_size,
                            full,
                            debug: request_debug,
                        };
                        let result = self.handle_node_get(get_args, &[], &[]);
                        Self::append_node_get_result(
                            result,
                            trimmed,
                            &mode,
                            &mut output,
                            &mut steps,
                        )?;
                    }
                    _ => unreachable!("only optimized SCL node commands are routed here"),
                }
                continue;
            }
            if scl_handled {
                continue;
            }
            // ---- end SCL dispatch ----

            let tokens = match kg::scl::tokenize_command(trimmed) {
                Ok(tokens) => tokens,
                Err(err) => {
                    if mode == "strict" {
                        return Err(McpError::invalid_params(
                            "invalid command",
                            Some(json!({ "command": trimmed, "error": err })),
                        ));
                    }
                    output.push_str("> ");
                    output.push_str(trimmed);
                    output.push('\n');
                    output.push_str(&format!("ERROR: {err}\n"));
                    steps.push(json!({
                        "cmd": trimmed,
                        "kind": "kg",
                        "ok": false,
                        "error": err,
                    }));
                    continue;
                }
            };

            if tokens.is_empty() {
                continue;
            }

            let normalized = normalize_canonical_args(tokens);
            let mut args = normalized.args;
            let global_options = normalized.global_options;
            let graph_options = normalized.graph_options;
            let has_graph_wrapper = normalized.has_graph_wrapper;
            if args.is_empty() {
                continue;
            }

            let canonical_scope = classify_canonical_scope(&args, has_graph_wrapper);
            if matches!(
                canonical_scope,
                CanonicalScope::GraphScoped | CanonicalScope::InvalidGraphFragment
            ) {
                match selected_graph.as_ref() {
                    Some(graph) => {
                        if canonical_scope == CanonicalScope::GraphScoped {
                            let mut scoped_args = Vec::with_capacity(args.len() + 1);
                            scoped_args.push(graph.clone());
                            scoped_args.extend(args);
                            args = scoped_args;
                        }
                    }
                    None => {
                        push_graph_required_error(&mode, trimmed, &mut output, &mut steps)?;
                        continue;
                    }
                }
            }

            if let Some(find_args) = parse_node_find_args(&args) {
                let result = match find_args {
                    Ok(mut find_args) => {
                        find_args.debug = request_debug;
                        self.handle_node_find(find_args, &global_options, &graph_options)
                    }
                    Err(err) => Err(McpError::invalid_params(
                        "invalid node find command",
                        Some(json!({ "command": trimmed, "error": err })),
                    )),
                };
                Self::append_node_find_result(result, trimmed, &mode, &mut output, &mut steps)?;
                continue;
            }

            if let Some(get_args) = parse_node_get_args(&args) {
                let result = match get_args {
                    Ok(mut get_args) => {
                        get_args.debug = request_debug;
                        self.handle_node_get(get_args, &global_options, &graph_options)
                    }
                    Err(err) => Err(McpError::invalid_params(
                        "invalid node get command",
                        Some(json!({ "command": trimmed, "error": err })),
                    )),
                };
                Self::append_node_get_result(result, trimmed, &mode, &mut output, &mut steps)?;
                continue;
            }

            let mut execution_args = global_options;
            if matches!(
                canonical_scope,
                CanonicalScope::GraphScoped | CanonicalScope::ExplicitGraph
            ) && (!execution_args.is_empty() || !graph_options.is_empty())
            {
                execution_args.push("graph".to_owned());
                execution_args.extend(graph_options);
            } else {
                execution_args.extend(graph_options);
            }
            execution_args.extend(args.clone());

            match self.execute_kg_for("kg", execution_args, request_debug) {
                Ok(tool_result) => {
                    let stdout = Self::render_text_content(&tool_result);
                    push_command_step(&mut output, &mut steps, trimmed, &stdout);
                }
                Err(err) => {
                    if mode == "strict" {
                        return Err(err);
                    }
                    let msg = err.to_string();
                    output.push_str("> ");
                    output.push_str(trimmed);
                    output.push('\n');
                    output.push_str(&format!("ERROR: {msg}\n"));
                    steps.push(json!({
                        "cmd": trimmed,
                        "kind": "kg",
                        "ok": false,
                        "error": msg,
                    }));
                }
            }
        }

        let has_step_errors = steps
            .iter()
            .any(|step| matches!(step.get("ok"), Some(serde_json::Value::Bool(false))));

        Ok(CallToolResult {
            content: vec![Content::text(output)],
            structured_content: Some(json!({
                "steps": steps,
            })),
            is_error: Some(has_step_errors),
            meta: None,
        })
    }

    #[tool(
        name = "kg_schema",
        description = "Return valid node types, relations, ID prefixes, and edge rules."
    )]
    fn kg_schema(
        &self,
        Parameters(_args): Parameters<EmptyArgs>,
    ) -> Result<CallToolResult, McpError> {
        let type_to_prefix: HashMap<&str, &str> = kg::TYPE_TO_PREFIX.iter().copied().collect();
        let edge_rules: Vec<_> = kg::EDGE_TYPE_RULES
            .iter()
            .map(|(rel, src, tgt)| {
                json!({
                    "relation": rel,
                    "valid_source_types": src,
                    "valid_target_types": tgt,
                })
            })
            .collect();

        let schema_text = format!(
            "## Valid Node Types\n{}\n\n## Valid Relations\n{}\n\n## Type to ID Prefix\n{}\n\n## Edge Rules\n{}",
            kg::VALID_TYPES.join(", "),
            kg::VALID_RELATIONS.join(", "),
            type_to_prefix
                .iter()
                .map(|(t, p)| format!("{} -> {}", t, p))
                .collect::<Vec<_>>()
                .join("\n"),
            edge_rules
                .iter()
                .map(|r| format!(
                    "{}: {} -> {}",
                    r["relation"], r["valid_source_types"], r["valid_target_types"]
                ))
                .collect::<Vec<_>>()
                .join("\n")
        );

        Ok(CallToolResult {
            content: vec![Content::text(schema_text)],
            structured_content: Some(json!({
                "valid_node_types": kg::VALID_TYPES,
                "valid_relations": kg::VALID_RELATIONS,
                "type_to_prefix": type_to_prefix,
                "edge_rules": edge_rules,
            })),
            is_error: Some(false),
            meta: None,
        })
    }

    #[tool(
        name = "kg_help",
        description = "Return detailed manual with examples for a kg domain: node, edge, graph, schema, kql, batch, script, all."
    )]
    fn kg_help(
        &self,
        Parameters(args): Parameters<KgHelpArgs>,
    ) -> Result<CallToolResult, McpError> {
        let help_text = get_help(&args.domain);
        Ok(CallToolResult {
            content: vec![Content::text(help_text)],
            structured_content: Some(json!({
                "domain": args.domain,
                "available_domains": ["node", "edge", "graph", "schema", "kql", "batch", "script", "all"],
            })),
            is_error: Some(false),
            meta: None,
        })
    }
}

#[prompt_router]
impl KgMcpServer {
    #[prompt(
        name = "kg_workflow_prompt",
        description = "Prompt template for planning kg operations"
    )]
    async fn kg_workflow_prompt(
        &self,
        Parameters(args): Parameters<KgPromptArgs>,
    ) -> Result<GetPromptResult, McpError> {
        let text = format!(
            "Use kg MCP tools to achieve this goal on graph `{}`: {}. First call `kg_schema` and `kg <graph> stats`, then `kg <graph> node find` to discover, then do safe mutations, and finally run `kg <graph> check`. Use `kg_help <domain>` for detailed usage.",
            args.graph, args.goal
        );
        Ok(GetPromptResult {
            description: Some("Recommended workflow for safe kg edits".to_owned()),
            messages: vec![PromptMessage::new_text(PromptMessageRole::User, text)],
        })
    }

    #[prompt(
        name = "kg_collaborative_prompt",
        description = "Collaborative graph improvement session - analyze gaps and work with user to fill them"
    )]
    async fn kg_collaborative_prompt(
        &self,
        Parameters(args): Parameters<KgPromptArgs>,
    ) -> Result<GetPromptResult, McpError> {
        let text = format!(
            r#"You are helping improve the knowledge graph `{}`. Your goal: {}

WORKFLOW:
1. Use `kg <graph> gap-summary` to get all quality gaps at once
2. Present the top priorities to the user in Polish, asking which they want to work on
3. For each gap, ask the user specific questions to gather missing information
4. Use `kg <graph> node add` or `kg <graph> node modify` to fill the gaps based on user input
5. Use `kg <graph> edge add` to create connections
6. Run `kg <graph> check` to verify integrity

IMPORTANT RULES:
- Always ask ONE gap at a time - don't overwhelm the user
- Provide context: show what already exists in the graph
- Accept partial information - even 1 fact is better than none
- Mark user-provided content with --source "user-input"
- After adding nodes, verify with `kg <graph> node get`

Example question for missing description:
"Węzeł '{}' nie ma opisu. Co to jest w 1-2 zdaniach?"

Example question for missing facts:
"Jakie 2-3 najważniejsze rzeczy warto wiedzieć o '{}'?""#,
            args.graph, args.goal, "{node_id}", "{node_name}"
        );
        Ok(GetPromptResult {
            description: Some("Collaborative graph improvement with user".to_owned()),
            messages: vec![PromptMessage::new_text(PromptMessageRole::User, text)],
        })
    }
}

#[tool_handler]
#[prompt_handler]
impl ServerHandler for KgMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::default(),
            capabilities: ServerCapabilities::builder()
                .enable_tools()
                .enable_prompts()
                .enable_resources()
                .build(),
            server_info: Implementation {
                name: "kg-mcp".to_owned(),
                title: Some("kg MCP server".to_owned()),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                description: Some("MCP server for the kg knowledge graph CLI".to_owned()),
                icons: None,
                website_url: None,
            },
            instructions: Some(
                "Use the kg tool for all commands and full CLI coverage. Use kg_schema to discover the graph schema and kg_help for command syntax."
                    .to_owned(),
            ),
        }
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let resources = vec![
            RawResource::new("kg://cwd", "Current working directory").no_annotation(),
            RawResource::new("kg://graphs", "Discovered graph files").no_annotation(),
        ];
        Ok(ListResourcesResult {
            resources,
            next_cursor: None,
            meta: None,
        })
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        Ok(ListResourceTemplatesResult {
            resource_templates: vec![RawResourceTemplate {
                uri_template: "kg://graph/{graph}".to_owned(),
                name: "Graph summary by graph name".to_owned(),
                title: None,
                description: Some(
                    "Runs `kg <graph> stats --by-type --by-relation` and returns the text output"
                        .to_owned(),
                ),
                mime_type: Some("text".to_owned()),
                icons: None,
            }
            .no_annotation()],
            next_cursor: None,
            meta: None,
        })
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResult, McpError> {
        let uri = request.uri;
        let text = if uri.as_str() == "kg://cwd" {
            self.cwd.display().to_string()
        } else if uri.as_str() == "kg://graphs" {
            serde_json::to_string_pretty(&discover_graphs(&self.cwd)).map_err(|err| {
                McpError::internal_error(
                    "failed to encode graphs",
                    Some(json!({ "error": err.to_string() })),
                )
            })?
        } else if let Some(graph_name) = uri.as_str().strip_prefix("kg://graph/") {
            self.run_kg(
                vec![
                    OsString::from("kg"),
                    OsString::from(graph_name),
                    OsString::from("stats"),
                    OsString::from("--by-type"),
                    OsString::from("--by-relation"),
                ],
                "read_resource",
                "graph stats resource",
                false,
            )
            .map_err(|err| {
                McpError::internal_error(
                    "failed to render graph resource",
                    Some(json!({ "error": err.to_string(), "graph": graph_name })),
                )
            })?
        } else {
            return Err(McpError::resource_not_found(
                "resource_not_found",
                Some(json!({ "uri": uri.as_str() })),
            ));
        };

        Ok(ReadResourceResult {
            contents: vec![ResourceContents::text(text, uri)],
        })
    }
}

fn discover_graphs(cwd: &Path) -> Vec<String> {
    let mut paths = vec![default_graph_root(cwd), cwd.join(".kg").join("graphs")];
    paths.sort();
    paths.dedup();

    let mut graphs = Vec::new();
    for dir in paths {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
                graphs.push(path.display().to_string());
            }
        }
    }
    graphs.sort();
    graphs.dedup();
    graphs
}

fn default_graph_root(cwd: &Path) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    match home {
        Some(home) => home.join(".kg").join("graphs"),
        None => cwd.join(".kg").join("graphs"),
    }
}

fn scl_requires_graph(line: &kg::scl::CanonicalLine) -> bool {
    match line {
        kg::scl::CanonicalLine::NodeFind { .. }
        | kg::scl::CanonicalLine::NodeGet { .. }
        | kg::scl::CanonicalLine::NodeAdd { .. }
        | kg::scl::CanonicalLine::NodeModify { .. }
        | kg::scl::CanonicalLine::NodeRemove { .. }
        | kg::scl::CanonicalLine::EdgeAdd { .. }
        | kg::scl::CanonicalLine::EdgeRemove { .. }
        | kg::scl::CanonicalLine::ListNodes
        | kg::scl::CanonicalLine::ListEdges => true,
        kg::scl::CanonicalLine::Stats { graph: None } => true,
        kg::scl::CanonicalLine::ListTypes
        | kg::scl::CanonicalLine::ListRelations
        | kg::scl::CanonicalLine::ListGraphs
        | kg::scl::CanonicalLine::Help { .. }
        | kg::scl::CanonicalLine::Stats { graph: Some(_) } => false,
    }
}

fn graph_required_message() -> &'static str {
    "graph is required: supply the top-level `graph` argument, add `use <graph>`, or prefix canonical syntax with `kg <graph> ...`"
}

fn push_graph_required_error(
    mode: &str,
    command: &str,
    output: &mut String,
    steps: &mut Vec<Value>,
) -> Result<(), McpError> {
    let message = graph_required_message();
    if mode == "strict" {
        return Err(McpError::invalid_params(
            message,
            Some(json!({
                "command": command,
                "error": "graph_required",
                "message": message,
            })),
        ));
    }

    output.push_str("> ");
    output.push_str(command);
    output.push('\n');
    output.push_str("ERROR: ");
    output.push_str(message);
    output.push('\n');
    steps.push(json!({
        "cmd": command,
        "kind": "validation",
        "ok": false,
        "error": message,
    }));
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CanonicalScope {
    Global,
    GraphScoped,
    InvalidGraphFragment,
    ExplicitGraph,
    Passthrough,
}

// This is the auditable MCP-side mirror of cli::GraphCommand. Keeping the
// command names together makes the canonical-fragment boundary explicit,
// including commands that also have a top-level CLI form (vectors).
const GRAPH_SCOPED_CANONICAL_COMMANDS: &[&str] = &[
    "node",
    "edge",
    "note",
    "stats",
    "schema",
    "list",
    "check",
    "audit",
    "quality",
    "missing-descriptions",
    "missing-facts",
    "duplicates",
    "edge-gaps",
    "clusters",
    "export-html",
    "access-log",
    "access-stats",
    "access-paths",
    "import-csv",
    "import-md",
    "kql",
    "annotate",
    "facts",
    "export-json",
    "import-json",
    "export-dot",
    "export-mermaid",
    "export-graphml",
    "export-md",
    "split",
    "vectors",
    "as-of",
    "history",
    "timeline",
    "diff-as-of",
    "baseline",
    "score-all",
];

// These are the true top-level commands that do not select a graph. The
// `graph` wrapper is removed before this classification, so `graph create`
// remains a valid graph-admin operation.
const GLOBAL_CANONICAL_COMMANDS: &[&str] = &["init", "create", "diff", "merge", "list"];

struct NormalizedCanonicalArgs {
    args: Vec<String>,
    global_options: Vec<String>,
    graph_options: Vec<String>,
    has_graph_wrapper: bool,
}

fn graph_cli_args(
    global_options: &[String],
    graph_options: &[String],
    command_args: Vec<String>,
) -> Vec<OsString> {
    let mut args =
        Vec::with_capacity(command_args.len() + global_options.len() + graph_options.len() + 2);
    args.push(OsString::from("kg"));
    args.extend(global_options.iter().cloned().map(OsString::from));
    if !global_options.is_empty() || !graph_options.is_empty() {
        // The shorthand graph normalization cannot run before a global flag;
        // make the graph subcommand explicit for clap.
        args.push(OsString::from("graph"));
        args.extend(graph_options.iter().cloned().map(OsString::from));
    }
    args.extend(command_args.into_iter().map(OsString::from));
    args
}

// Root and graph-level options mirror the grammar in src/cli.rs. Arity is
// explicit so normalization can extract options without treating their
// values as graph or command arguments.
#[derive(Debug, Clone, Copy)]
struct CliOption {
    name: &'static str,
    arity: usize,
    scope: CliOptionScope,
}

#[derive(Debug, Clone, Copy)]
enum CliOptionScope {
    Root,
    Graph,
}

const CLI_OPTIONS: &[CliOption] = &[
    CliOption {
        name: "--event-log",
        arity: 0,
        scope: CliOptionScope::Root,
    },
    CliOption {
        name: "--legacy",
        arity: 0,
        scope: CliOptionScope::Graph,
    },
];

fn cli_option(value: &str) -> Option<(CliOption, bool)> {
    CLI_OPTIONS.iter().copied().find_map(|option| {
        if value == option.name {
            Some((option, false))
        } else if value.starts_with(option.name)
            && value.as_bytes().get(option.name.len()) == Some(&b'=')
        {
            Some((option, true))
        } else {
            None
        }
    })
}

fn normalize_canonical_args(mut tokens: Vec<String>) -> NormalizedCanonicalArgs {
    while tokens.first().is_some_and(|token| token == "kg") {
        tokens.remove(0);
    }

    let mut global_options = Vec::new();
    let mut args = Vec::with_capacity(tokens.len());
    let mut index = 0;
    let mut options_terminated = false;
    while index < tokens.len() {
        if !options_terminated && tokens[index] == "--" {
            args.push(tokens[index].clone());
            options_terminated = true;
            index += 1;
            continue;
        }
        if !options_terminated
            && let Some((option, has_attached_value)) = cli_option(&tokens[index])
                .filter(|(option, _)| matches!(option.scope, CliOptionScope::Root))
        {
            global_options.push(tokens[index].clone());
            index += 1;
            if !has_attached_value {
                for _ in 0..option.arity {
                    if let Some(value) = tokens.get(index) {
                        global_options.push(value.clone());
                        index += 1;
                    }
                }
            }
            continue;
        }
        args.push(tokens[index].clone());
        index += 1;
    }

    let has_graph_wrapper = args.first().is_some_and(|token| token == "graph");
    if has_graph_wrapper {
        args.remove(0);
        let graph_options = extract_graph_wrapper_options(&mut args);
        return NormalizedCanonicalArgs {
            args,
            global_options,
            graph_options,
            has_graph_wrapper,
        };
    }

    NormalizedCanonicalArgs {
        args,
        global_options,
        graph_options: Vec::new(),
        has_graph_wrapper,
    }
}

fn extract_graph_wrapper_options(args: &mut Vec<String>) -> Vec<String> {
    let original = args.clone();
    let mut graph_options = Vec::new();

    if args.first().is_some_and(|token| token == "--") {
        return graph_options;
    }

    while args.first().is_some_and(|token| token == "--legacy") {
        graph_options.push(args.remove(0));
    }

    let Some(graph_name) = (!args.is_empty()).then(|| args.remove(0)) else {
        *args = original;
        return Vec::new();
    };

    while args.first().is_some_and(|token| token == "--legacy") {
        graph_options.push(args.remove(0));
    }

    let mut normalized = vec![graph_name];
    normalized.append(args);
    *args = normalized;
    graph_options
}

fn is_graph_scoped_canonical_command(value: &str) -> bool {
    GRAPH_SCOPED_CANONICAL_COMMANDS.contains(&value)
}

fn is_global_canonical_command(args: &[String]) -> bool {
    let Some(value) = args.first() else {
        return false;
    };
    if value == "list" {
        // `kg list` is global graph administration; graph list uses the
        // graph-specific filters exposed by GraphCommand::List, including
        // their short and equals-value forms.
        return !args.iter().skip(1).any(|arg| is_graph_list_option(arg));
    }
    GLOBAL_CANONICAL_COMMANDS.contains(&value.as_str())
}

fn is_graph_list_option(arg: &str) -> bool {
    matches!(
        arg,
        "--type" | "--since" | "--limit" | "--fields" | "-s" | "-l"
    ) || ["--type=", "--since=", "--limit=", "--fields=", "-s=", "-l="]
        .iter()
        .any(|prefix| arg.starts_with(prefix))
        || arg
            .strip_prefix("-s")
            .is_some_and(|value| !value.is_empty())
        || arg
            .strip_prefix("-l")
            .is_some_and(|value| !value.is_empty())
}

/// Classify the already-normalized canonical CLI shape. A raw `kg`/`graph`
/// prefix is explicit syntax; otherwise a known GraphCommand at position zero
/// is a graph-scoped fragment that should use the MCP graph context.
fn classify_canonical_scope(args: &[String], has_explicit_prefix: bool) -> CanonicalScope {
    let Some(first) = args.first() else {
        return CanonicalScope::Passthrough;
    };

    if is_global_canonical_command(args) {
        return CanonicalScope::Global;
    }
    if has_explicit_prefix {
        return CanonicalScope::ExplicitGraph;
    }
    if cli_option(first).is_some_and(|(option, _)| matches!(option.scope, CliOptionScope::Graph)) {
        return CanonicalScope::InvalidGraphFragment;
    }
    if is_graph_scoped_canonical_command(first) {
        return CanonicalScope::GraphScoped;
    }
    if args
        .get(1)
        .is_some_and(|command| is_graph_scoped_canonical_command(command))
    {
        return CanonicalScope::ExplicitGraph;
    }
    CanonicalScope::Passthrough
}

fn parse_node_find_args(args: &[String]) -> Option<Result<NodeFindArgs, String>> {
    if args.len() < 3 {
        return None;
    }
    if args[1] != "node" || args[2] != "find" {
        return None;
    }
    if args.len() < 4 {
        return Some(Err("missing query".to_owned()));
    }

    let graph = args[0].clone();
    let mut queries = Vec::new();
    let mut options_terminated = false;
    let mut limit = None;
    let mut output_size = None;
    let mut mode = None;
    let mut full = false;

    let mut i = 3;
    while i < args.len() {
        let token = &args[i];
        if options_terminated {
            queries.push(token.clone());
            i += 1;
            continue;
        }
        if token == "--" {
            options_terminated = true;
            i += 1;
            continue;
        }
        if token == "--limit" {
            i += 1;
            if i >= args.len() {
                return Some(Err("missing value for --limit".to_owned()));
            }
            let value = args[i]
                .parse::<usize>()
                .map_err(|_| "invalid value for --limit".to_owned());
            match value {
                Ok(n) => limit = Some(n),
                Err(err) => return Some(Err(err)),
            }
            i += 1;
            continue;
        }
        if token == "--output-size" {
            i += 1;
            if i >= args.len() {
                return Some(Err("missing value for --output-size".to_owned()));
            }
            let value = args[i]
                .parse::<usize>()
                .map_err(|_| "invalid value for --output-size".to_owned());
            match value {
                Ok(n) => output_size = Some(n),
                Err(err) => return Some(Err(err)),
            }
            i += 1;
            continue;
        }
        if token == "--mode" {
            i += 1;
            if i >= args.len() {
                return Some(Err("missing value for --mode".to_owned()));
            }
            mode = Some(args[i].clone());
            i += 1;
            continue;
        }
        if token == "--full" {
            full = true;
            i += 1;
            continue;
        }
        if token.starts_with("--") {
            return Some(Err(format!("unknown option: {token}")));
        }
        queries.push(token.clone());
        i += 1;
    }

    if queries.is_empty() {
        return Some(Err("missing query".to_owned()));
    }

    Some(Ok(NodeFindArgs {
        graph,
        queries,
        options_terminated,
        limit,
        output_size,
        mode,
        full,
        debug: false,
    }))
}

fn parse_node_get_args(args: &[String]) -> Option<Result<NodeGetArgs, String>> {
    if args.len() < 4 {
        return None;
    }
    if args[1] != "node" || args[2] != "get" {
        return None;
    }

    let graph = args[0].clone();
    let mut options_terminated = false;
    let (id, mut i) = if args[3] == "--" {
        options_terminated = true;
        if args.len() < 5 {
            return Some(Err("missing node id after --".to_owned()));
        }
        (args[4].clone(), 5)
    } else {
        (args[3].clone(), 4)
    };
    if id.is_empty() {
        return Some(Err("missing node id".to_owned()));
    }

    let mut output_size = None;
    let mut full = false;

    while i < args.len() {
        let token = &args[i];
        if token == "--" {
            options_terminated = true;
            i += 1;
            continue;
        }
        if options_terminated {
            return Some(Err(format!("unexpected argument: {token}")));
        }
        if token == "--output-size" {
            i += 1;
            if i >= args.len() {
                return Some(Err("missing value for --output-size".to_owned()));
            }
            let value = args[i]
                .parse::<usize>()
                .map_err(|_| "invalid value for --output-size".to_owned());
            match value {
                Ok(n) => output_size = Some(n),
                Err(err) => return Some(Err(err)),
            }
            i += 1;
            continue;
        }
        if token == "--full" {
            full = true;
            i += 1;
            continue;
        }
        if token.starts_with("--") {
            return Some(Err(format!("unknown option: {token}")));
        }
        return Some(Err(format!("unexpected argument: {token}")));
    }

    Some(Ok(NodeGetArgs {
        graph,
        id,
        options_terminated,
        output_size,
        full,
        debug: false,
    }))
}

fn panic_payload_to_string(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

fn classify_kg_error(message: &str) -> (ErrorCode, &'static str, &'static str, i32) {
    if looks_like_permission_error(message) {
        return (
            ErrorCode(-32012),
            "kg command permission denied",
            "permission_denied",
            1,
        );
    }
    if looks_like_validation_error(message) {
        return (
            ErrorCode(-32011),
            "kg command validation error",
            "validation_error",
            2,
        );
    }
    if looks_like_parse_error(message) {
        return (
            ErrorCode(-32011),
            "kg command parse error",
            "parse_error",
            2,
        );
    }
    (ErrorCode(-32010), "kg command failed", "command_failed", 1)
}

fn looks_like_parse_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("usage:")
        || lower.contains("for more information, try")
        || lower.contains("unexpected argument")
        || lower.contains("unrecognized subcommand")
        || lower.contains("required arguments were not provided")
        || lower.contains("a value is required")
}

fn looks_like_validation_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("importance must be in range")
        || lower.contains("at least one --source is required")
        || lower.contains("is required")
        || lower.contains("invalid")
        || lower.contains("must be in range")
}

fn looks_like_permission_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("permission denied") || lower.contains("os error 13")
}

fn error_hint(kind: &str) -> &'static str {
    match kind {
        "parse_error" => "Check command syntax and required arguments.",
        "validation_error" => {
            "Check importance (0-1 or 1-6), --source requirement, and other field constraints."
        }
        "permission_denied" => "Verify file permissions and graph path access.",
        _ => "Inspect stderr_tail for details.",
    }
}

fn last_lines(input: &str, max_lines: usize) -> String {
    if max_lines == 0 {
        return String::new();
    }
    let lines: Vec<&str> = input.lines().collect();
    if lines.is_empty() {
        return input.trim().to_owned();
    }
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

fn env_flag_enabled(name: &str) -> bool {
    match std::env::var(name) {
        Ok(raw) => {
            let normalized = raw.trim().to_ascii_lowercase();
            matches!(normalized.as_str(), "1" | "true" | "yes" | "on")
        }
        Err(_) => false,
    }
}

fn redact_cli_args(args: &[String]) -> Vec<String> {
    let mut redacted = Vec::with_capacity(args.len());
    let mut mask_next = false;
    for arg in args {
        if mask_next {
            redacted.push("***REDACTED***".to_owned());
            mask_next = false;
            continue;
        }

        if let Some((key, _value)) = arg.split_once('=')
            && is_sensitive_key(key)
        {
            redacted.push(format!("{key}=***REDACTED***"));
            continue;
        }

        if let Some(key) = arg.strip_prefix("--")
            && is_sensitive_key(key)
        {
            if arg.contains('=') {
                redacted.push(format!("--{key}=***REDACTED***"));
            } else {
                redacted.push(arg.clone());
                mask_next = true;
            }
            continue;
        }

        redacted.push(arg.clone());
    }
    redacted
}

fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("passwd")
        || lower.ends_with("key")
        || lower.contains("api_key")
}

fn to_base36(mut n: u64) -> String {
    const ALPH: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".to_owned();
    }
    let mut buf = [0u8; 13];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = ALPH[(n % 36) as usize];
        n /= 36;
    }
    String::from_utf8_lossy(&buf[i..]).to_string()
}

fn parse_find_total_results(rendered: &str) -> Option<usize> {
    let mut total = 0usize;
    let mut any = false;
    for line in rendered.lines() {
        let line = line.trim_end();
        if !line.starts_with("? ") {
            continue;
        }
        // Expected: "? query (N)" or "? query (shown/total)"
        let open = match line.rfind('(') {
            Some(v) => v,
            None => continue,
        };
        let close = match line.rfind(')') {
            Some(v) => v,
            None => continue,
        };
        if close <= open + 1 {
            continue;
        }
        let inside = match line.get(open + 1..close) {
            Some(v) => v,
            None => continue,
        };
        let count = if let Some((_, total)) = inside.split_once('/') {
            total.trim().parse::<usize>().ok()
        } else {
            inside.trim().parse::<usize>().ok()
        };
        if let Some(n) = count {
            total = total.saturating_add(n);
            any = true;
        }
    }
    any.then_some(total)
}

fn parse_find_candidate_ids(rendered: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in rendered.lines() {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix("# ")
            && let Some((id, _)) = rest.split_once(" | ")
        {
            let id = id.trim();
            if !id.is_empty() {
                ids.push(id.to_owned());
            }
        }
    }
    ids
}

fn is_read_only_tool(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "kg_node_find"
            | "kg_node_get"
            | "kg_stats"
            | "kg_check"
            | "kg_gap_summary"
            | "kg_quality"
            | "kg_access_log"
            | "kg_access_stats"
            | "kg_schema"
            | "kg_help"
    )
}

fn push_command_step(output: &mut String, steps: &mut Vec<Value>, command: &str, stdout: &str) {
    output.push_str("> ");
    output.push_str(command);
    output.push('\n');
    output.push_str(stdout);
    steps.push(json!({
        "cmd": command,
        "kind": "kg",
        "ok": true,
        "stdout": stdout,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_test_graph_workspace(cwd: &Path) {
        fs::create_dir_all(cwd.join(".kg/graphs")).expect("create graph root");
        fs::write(
            cwd.join(".kg.toml"),
            "graphs.fridge = \".kg/graphs/fridge.json\"\n",
        )
        .expect("write config");
        fs::write(
            cwd.join(".kg/graphs/fridge.json"),
            include_str!("../../graph-example-fridge.json"),
        )
        .expect("write fixture");
    }

    fn load_test_graph(cwd: &Path) -> kg::GraphFile {
        let kg_path = cwd.join(".kg/graphs/fridge.kg");
        let json_path = cwd.join(".kg/graphs/fridge.json");
        let path = if kg_path.exists() { kg_path } else { json_path };
        kg::GraphFile::load(&path).expect("load graph")
    }

    #[test]
    fn parse_node_find_args_parses_options() {
        let args = vec![
            "fridge".to_owned(),
            "node".to_owned(),
            "find".to_owned(),
            "lodowka".to_owned(),
            "--limit".to_owned(),
            "5".to_owned(),
            "--mode".to_owned(),
            "bm25".to_owned(),
            "--full".to_owned(),
        ];
        let parsed = parse_node_find_args(&args).expect("match").expect("ok");
        assert_eq!(parsed.graph, "fridge");
        assert_eq!(parsed.queries, vec!["lodowka"]);
        assert_eq!(parsed.limit, Some(5));
        assert_eq!(parsed.mode.as_deref(), Some("bm25"));
        assert!(parsed.full);
    }

    #[test]
    fn parse_node_get_args_rejects_unknown_option() {
        let args = vec![
            "fridge".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:refrigerator".to_owned(),
            "--nope".to_owned(),
        ];
        let err = parse_node_get_args(&args).expect("match").unwrap_err();
        assert!(err.contains("unknown option"));
    }

    #[test]
    fn parse_node_find_args_parses_output_size() {
        let args = vec![
            "fridge".to_owned(),
            "node".to_owned(),
            "find".to_owned(),
            "lodowka".to_owned(),
            "--output-size".to_owned(),
            "900".to_owned(),
        ];
        let parsed = parse_node_find_args(&args).expect("match").expect("ok");
        assert_eq!(parsed.output_size, Some(900));
    }

    #[test]
    fn parse_node_get_args_parses_output_size() {
        let args = vec![
            "fridge".to_owned(),
            "node".to_owned(),
            "get".to_owned(),
            "concept:refrigerator".to_owned(),
            "--output-size".to_owned(),
            "750".to_owned(),
        ];
        let parsed = parse_node_get_args(&args).expect("match").expect("ok");
        assert_eq!(parsed.output_size, Some(750));
    }

    #[test]
    fn parse_node_find_args_preserves_option_terminator_query() {
        let args = vec![
            "fridge".to_owned(),
            "node".to_owned(),
            "find".to_owned(),
            "--".to_owned(),
            "--event-log".to_owned(),
        ];
        let parsed = parse_node_find_args(&args).expect("match").expect("ok");
        assert!(parsed.options_terminated);
        assert_eq!(parsed.queries, vec!["--event-log"]);
    }

    #[test]
    fn normalize_canonical_args_separates_root_and_graph_options() {
        let normalized = normalize_canonical_args(
            ["kg", "graph", "--event-log", "--legacy", "fridge", "stats"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        );
        assert!(normalized.has_graph_wrapper);
        assert_eq!(normalized.global_options, vec!["--event-log"]);
        assert_eq!(normalized.graph_options, vec!["--legacy"]);
        assert_eq!(normalized.args, vec!["fridge", "stats"]);
    }

    #[test]
    fn parse_find_total_results_supports_shown_total_headers() {
        let rendered = "? lodowka (2/11)\n# concept:refrigerator | Lodowka [Concept]\n\n? api (1)\n# interface:smart_api | Smart API [Interface]\n";
        assert_eq!(parse_find_total_results(rendered), Some(12));
    }

    #[test]
    fn classify_kg_error_detects_parse_errors() {
        let message = "error: unexpected argument 'x' found\n\nUsage: kg graph";
        let (code, _msg, kind, exit_code) = classify_kg_error(message);
        assert_eq!(code.0, -32011);
        assert_eq!(kind, "parse_error");
        assert_eq!(exit_code, 2);
    }

    #[test]
    fn redact_cli_args_masks_sensitive_values() {
        let args = vec![
            "kg".to_owned(),
            "--token".to_owned(),
            "abc123".to_owned(),
            "api_key=secret123".to_owned(),
            "--mode".to_owned(),
            "bm25".to_owned(),
        ];
        let redacted = redact_cli_args(&args);
        assert_eq!(redacted[2], "***REDACTED***");
        assert_eq!(redacted[3], "api_key=***REDACTED***");
        assert_eq!(redacted[5], "bm25");
    }

    #[test]
    fn kg_script_edge_add_supports_detail_flag() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cwd = dir.path();
        write_test_graph_workspace(cwd);

        let server = KgMcpServer::new(cwd.to_path_buf()).expect("server");
        let result = server
            .kg(Parameters(KgScriptArgs {
                script: "fridge edge add process:defrost AVAILABLE_IN interface:smart_api --detail \"Proces rozmrazania dostepny z API\"".to_owned(),
                graph: None,
                mode: None,
                debug: false,
            }))
            .expect("kg script result");

        assert_eq!(result.is_error, Some(false));
        let graph = load_test_graph(cwd);
        let edge = graph
            .edges
            .iter()
            .find(|edge| {
                edge.source_id == "process:defrost"
                    && edge.relation == "AVAILABLE_IN"
                    && edge.target_id == "interface:smart_api"
            })
            .expect("edge added");
        assert_eq!(edge.properties.detail, "Proces rozmrazania dostepny z API");
    }

    #[test]
    fn kg_script_marks_error_when_step_fails_in_best_effort() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cwd = dir.path();
        write_test_graph_workspace(cwd);

        let server = KgMcpServer::new(cwd.to_path_buf()).expect("server");
        let result = server
            .kg(Parameters(KgScriptArgs {
                script: "fridge node get".to_owned(),
                graph: None,
                mode: Some("best_effort".to_owned()),
                debug: false,
            }))
            .expect("kg script result");

        assert_eq!(result.is_error, Some(true));
        let structured = result.structured_content.expect("structured content");
        assert_eq!(structured["steps"][0]["ok"], false);
        let error_text = structured["steps"][0]["error"]
            .as_str()
            .expect("error text");
        assert!(error_text.contains("node get") || error_text.contains("missing node id"));
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cwd = std::env::current_dir()?;
    let service = KgMcpServer::new(cwd)?;
    let server = service
        .serve((tokio::io::stdin(), tokio::io::stdout()))
        .await?;
    server.waiting().await?;
    Ok(())
}
