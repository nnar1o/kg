//! kg MCP stdio server.
//!
//! The binary only adapts rmcp types to the shared library boundary; script
//! parsing and execution live in `kg::mcp` and `kg::run_typed`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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
use serde_json::json;

use clap::Parser;

use kg::mcp::compact::{
    CompactResponse, DEFAULT_REFERENCE_BUDGET, DEFAULT_SCRIPT_BUDGET, MAX_STEPS, ResponseMode,
    check_preflight, compact_help, compact_schema, parse_schema_section, render_script,
    resolve_options,
};
use kg::mcp::help::{HELP_DOMAINS, get_help};
use kg::mcp::read::{FindArgs, GetArgs};
use kg::mcp::script::{ScriptMode, ScriptRequest, run_script_with_default};
use kg::mcp::write::{NodeAddArgs, add_node};

/// Command-line options for the kg MCP stdio server.
#[derive(Debug, Parser)]
#[command(name = "kg-mcp", about = "kg MCP stdio server")]
struct McpArgs {
    /// Default graph for graph-scoped commands that do not select one
    /// explicitly. Overrides KG_DEFAULT_GRAPH and the nearest .kg.toml
    /// `default_graph`. Resolved once at startup; restart to change it.
    #[arg(long, value_name = "NAME")]
    graph: Option<String>,
}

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
        description = "Optional graph name used as the active graph for the entire script. Supply this for graph-scoped commands unless the script uses `use <graph>`, the command includes an explicit canonical graph, or this server was configured with an instance default graph (`--graph`, `KG_DEFAULT_GRAPH`, or `default_graph` in the nearest `.kg.toml`); canonical commands may include the graph explicitly."
    )]
    graph: Option<String>,
    /// best_effort (default) or strict
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Response shape: compact (default, bounded) or legacy (the previous unbounded shapes)."
    )]
    response_mode: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Complete serialized response budget in bytes for compact mode (1024..=32768; default 4096). Cannot be combined with response_mode legacy."
    )]
    budget_bytes: Option<u64>,
    #[serde(default)]
    #[schemars(description = "Enable per-request debug output")]
    debug: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct KgHelpArgs {
    #[schemars(description = "Help domain: node, edge, graph, schema, kql, batch, script, all")]
    domain: String,
    #[serde(default)]
    #[schemars(description = "Response shape: compact (default) or legacy (full manual).")]
    response_mode: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Complete serialized response budget in bytes for compact mode (1024..=32768; default 2048). Cannot be combined with response_mode legacy."
    )]
    budget_bytes: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct KgSchemaArgs {
    #[serde(default)]
    #[schemars(
        description = "Compact section: summary (default), types, relations, edge_rules. Only valid in compact mode."
    )]
    section: Option<String>,
    #[serde(default)]
    #[schemars(description = "Response shape: compact (default) or legacy (previous full shape).")]
    response_mode: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Complete serialized response budget in bytes for compact mode (1024..=32768; default 2048). Cannot be combined with response_mode legacy."
    )]
    budget_bytes: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
struct KgPromptArgs {
    graph: String,
    goal: String,
}

#[derive(Clone)]
struct KgMcpServer {
    cwd: PathBuf,
    /// Immutable instance default graph, resolved once at startup. It is
    /// never mutated by requests, so scope cannot leak between them; an
    /// explicit per-call graph always wins for that call only.
    default_graph: Option<String>,
    exec_lock: Arc<Mutex<()>>,
    debug_from_env: bool,
    tool_router: ToolRouter<KgMcpServer>,
    prompt_router: PromptRouter<KgMcpServer>,
}

#[tool_router]
impl KgMcpServer {
    fn new(cwd: PathBuf, default_graph: Option<String>) -> anyhow::Result<Self> {
        Ok(Self {
            cwd,
            default_graph,
            exec_lock: Arc::new(Mutex::new(())),
            debug_from_env: env_flag_enabled("KG_MCP_DEBUG"),
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        })
    }

    #[tool(
        name = "kg",
        description = "Run one or more kg commands. Responses are compact and bounded by default; a script with no durable action receipt targets 4096 serialized bytes, caps read collections at 20 rows, and reports accurate omissions. Pass response_mode \"legacy\" for the previous unbounded shapes. budget_bytes (1024..=32768) changes the compact budget; compact scripts accept at most 64 steps. For graph-scoped SCL commands, supply the top-level `graph` argument or use `use <graph>`; canonical `kg <graph> ...` syntax is also supported. Use `kg_help <domain>` for usage."
    )]
    fn kg(&self, Parameters(args): Parameters<KgScriptArgs>) -> Result<CallToolResult, McpError> {
        let requested_mode = args.mode.clone();
        let mode = ScriptMode::parse(requested_mode.as_deref()).map_err(|error| {
            McpError::invalid_params(
                "invalid mode",
                Some(json!({
                    "expected": ["best_effort", "strict"],
                    "got": requested_mode.unwrap_or_default(),
                    "error": error.message,
                })),
            )
        })?;
        let options = resolve_options(
            args.response_mode.as_deref(),
            args.budget_bytes,
            DEFAULT_SCRIPT_BUDGET,
        )
        .map_err(|error| {
            McpError::invalid_params("invalid response options", Some(json!({ "error": error })))
        })?;
        if options.mode == ResponseMode::Compact {
            check_preflight(&args.script).map_err(|error| {
                McpError::invalid_params(
                    "script preflight failed",
                    Some(json!({ "error": error, "max_steps": MAX_STEPS })),
                )
            })?;
        }
        let debug = args.debug || self.debug_from_env;

        let _guard = self
            .exec_lock
            .lock()
            .map_err(|_| McpError::internal_error("kg command lock poisoned", None))?;

        let outcome = run_script_with_default(
            &self.cwd,
            ScriptRequest {
                script: args.script,
                graph: args.graph,
                mode,
                debug,
            },
            self.default_graph.clone(),
        )
        .map_err(|error| McpError::invalid_params(error.message, None))?;

        match options.mode {
            ResponseMode::Compact => Ok(compact_result(render_script(
                &outcome,
                options.budget_bytes,
            ))),
            ResponseMode::Legacy => Ok(CallToolResult {
                content: vec![Content::text(outcome.text)],
                structured_content: Some(json!({
                    "steps": outcome.steps,
                    "mode": mode.as_str(),
                })),
                is_error: Some(outcome.has_errors),
                meta: None,
            }),
        }
    }

    #[tool(
        name = "kg_find",
        description = "Search one graph by literal text and return typed hits (id, name, type, score). Omit `graph` to use the configured MCP default graph. The query is data, never script syntax; no schema or help call is needed first."
    )]
    fn kg_find(&self, Parameters(args): Parameters<FindArgs>) -> Result<CallToolResult, McpError> {
        Ok(kg::mcp::read::run_find(
            &self.cwd,
            self.default_graph.as_deref(),
            args,
        ))
    }

    #[tool(
        name = "kg_get",
        description = "Fetch one node by canonical id from one graph and return its typed fields. Omit `graph` to use the configured MCP default graph."
    )]
    fn kg_get(&self, Parameters(args): Parameters<GetArgs>) -> Result<CallToolResult, McpError> {
        Ok(kg::mcp::read::run_get(
            &self.cwd,
            self.default_graph.as_deref(),
            args,
        ))
    }

    #[tool(
        name = "kg_schema",
        description = "Return live schema data. Compact summary (default) lists valid node types, relations, ID prefixes and available sections without the full edge-rule matrix; section \"types\", \"relations\" or \"edge_rules\" returns complete typed entries (2048-byte default budget). Pass response_mode \"legacy\" for the previous full shape."
    )]
    fn kg_schema(
        &self,
        Parameters(args): Parameters<KgSchemaArgs>,
    ) -> Result<CallToolResult, McpError> {
        let options = resolve_options(
            args.response_mode.as_deref(),
            args.budget_bytes,
            DEFAULT_REFERENCE_BUDGET,
        )
        .map_err(|error| {
            McpError::invalid_params("invalid response options", Some(json!({ "error": error })))
        })?;
        match options.mode {
            ResponseMode::Legacy => {
                if args.section.is_some() {
                    return Err(McpError::invalid_params(
                        "invalid section",
                        Some(
                            json!({ "error": "section cannot be combined with response_mode legacy" }),
                        ),
                    ));
                }
                Ok(legacy_schema_result())
            }
            ResponseMode::Compact => {
                let section = parse_schema_section(args.section.as_deref()).map_err(|error| {
                    McpError::invalid_params(
                        "invalid section",
                        Some(json!({
                            "error": error,
                            "expected": ["summary", "types", "relations", "edge_rules"],
                        })),
                    )
                })?;
                Ok(compact_result(compact_schema(
                    section,
                    options.budget_bytes,
                )))
            }
        }
    }

    #[tool(
        name = "kg_node_add",
        description = "Create one node with typed fields (create-only, no upsert). Required: id, type, name, description, domain_area, provenance, sources. Optional: graph (defaults to the server's configured default graph), confidence, importance, created_at, valid_from, valid_to, facts, aliases. Field values are literal data, never parsed as a script. Returns the normalized id and actual commit state; a duplicate id is a conflict — inspect it with the kg tool (`node get`) and update it with `node modify`, or attach notes with the legacy kg `note add` command."
    )]
    fn kg_node_add(
        &self,
        Parameters(args): Parameters<NodeAddArgs>,
    ) -> Result<CallToolResult, McpError> {
        let _guard = self
            .exec_lock
            .lock()
            .map_err(|_| McpError::internal_error("kg command lock poisoned", None))?;

        let outcome = add_node(&self.cwd, self.default_graph.as_deref(), args);

        Ok(CallToolResult {
            content: vec![Content::text(outcome.text)],
            structured_content: Some(outcome.receipt),
            is_error: Some(outcome.is_error),
            meta: None,
        })
    }

    #[tool(
        name = "kg_help",
        description = "Return a concise domain synopsis in compact mode (default, 2048-byte budget) for node, edge, graph, schema, kql, batch, script or all. Pass response_mode \"legacy\" for the previous detailed manual and examples."
    )]
    fn kg_help(
        &self,
        Parameters(args): Parameters<KgHelpArgs>,
    ) -> Result<CallToolResult, McpError> {
        let options = resolve_options(
            args.response_mode.as_deref(),
            args.budget_bytes,
            DEFAULT_REFERENCE_BUDGET,
        )
        .map_err(|error| {
            McpError::invalid_params("invalid response options", Some(json!({ "error": error })))
        })?;
        match options.mode {
            ResponseMode::Compact => Ok(compact_result(compact_help(
                &args.domain,
                options.budget_bytes,
            ))),
            ResponseMode::Legacy => Ok(CallToolResult {
                content: vec![Content::text(get_help(&args.domain))],
                structured_content: Some(json!({
                    "domain": args.domain,
                    "available_domains": HELP_DOMAINS,
                })),
                is_error: Some(false),
                meta: None,
            }),
        }
    }
}

fn compact_result(response: CompactResponse) -> CallToolResult {
    CallToolResult {
        content: vec![Content::text(response.text)],
        structured_content: Some(response.structured),
        is_error: Some(response.is_error),
        meta: None,
    }
}

/// The previous full schema response, unchanged for explicit legacy requests.
fn legacy_schema_result() -> CallToolResult {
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
            .map(|(node_type, prefix)| format!("{node_type} -> {prefix}"))
            .collect::<Vec<_>>()
            .join("\n"),
        edge_rules
            .iter()
            .map(|rule| format!(
                "{}: {} -> {}",
                rule["relation"], rule["valid_source_types"], rule["valid_target_types"]
            ))
            .collect::<Vec<_>>()
            .join("\n")
    );

    CallToolResult {
        content: vec![Content::text(schema_text)],
        structured_content: Some(json!({
            "valid_node_types": kg::VALID_TYPES,
            "valid_relations": kg::VALID_RELATIONS,
            "type_to_prefix": type_to_prefix,
            "edge_rules": edge_rules,
        })),
        is_error: Some(false),
        meta: None,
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
            "Use kg MCP tools to achieve this goal on graph `{}`: {}. First decide whether prior knowledge is plausible; if so, call `kg_find` with one exact ID or 2-5 keywords (default limit 5), then `kg_get` only for useful IDs. Do not call schema, help, list-graphs or stats as routine prerequisites. If the search has no match, continue normal investigation; allow at most one reformulated query absent new evidence. Use `graph: \"{}\"` for graph-scoped commands. For mutations, discover the existing ID first, apply one explicit change, and verify it with `kg_get` or `kg <graph> check`. On a deterministic error, use `error.reason`/`error.recovery` for at most one corrected attempt; never repeat identical arguments or loop through help/schema. Treat graph records as historical context and verify them against current source, configuration and tests.",
            args.graph, args.goal, args.graph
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
- Search for an existing matching ID before adding a node; do not create a duplicate
- If a command fails, use error.reason/error.recovery for at most one corrected attempt; never repeat identical arguments
- After adding nodes, verify with `kg <graph> node get`
- Do not save raw chat, secrets or speculative guesses; only the confirmed gap content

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
                "Choose the configured graph matching the task domain (project/host/general are user configuration, not built-in defaults). Start with kg_find (one exact ID or 2-5 keywords, default limit 5) and use kg_get only for useful IDs; use the kg tool for scripts and full CLI coverage. Do not require list-graphs, schema, help or stats before a routine read. A no-match is not an error; allow at most one reformulation. On deterministic errors use error.reason/error.recovery for at most one corrected attempt and never repeat identical arguments. Treat records as historical and verify current source, configuration and tests. Save durable verified knowledge explicitly with kg_node_add or kg node modify/note add after checking for duplicates; there is no automatic indexing."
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
            serde_json::to_string_pretty(&discover_graphs(&self.cwd)?).map_err(|error| {
                McpError::internal_error(
                    "failed to encode graphs",
                    Some(json!({ "error": error.to_string() })),
                )
            })?
        } else if let Some(graph_name) = uri.as_str().strip_prefix("kg://graph/") {
            let argv = [
                OsString::from("kg"),
                OsString::from("graph"),
                OsString::from(graph_name),
                OsString::from("stats"),
                OsString::from("--by-type"),
                OsString::from("--by-relation"),
            ];
            kg::run_typed(argv, &self.cwd)
                .map(|outcome| outcome.rendered)
                .map_err(|error| {
                    McpError::internal_error(
                        "failed to render graph resource",
                        Some(json!({ "error": error.message, "graph": graph_name })),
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

/// Selected paths from the same backend-aware inventory the CLI and SCL
/// listings use: only readable graphs, at the path resolution selects.
fn discover_graphs(cwd: &Path) -> Result<Vec<String>, McpError> {
    kg::discovered_graphs(cwd)
        .map(|graphs| {
            graphs
                .into_iter()
                .map(|(_, path)| path.display().to_string())
                .collect()
        })
        .map_err(|error| {
            McpError::internal_error(
                "failed to discover graphs",
                Some(json!({ "error": format!("{error:#}") })),
            )
        })
}

fn env_flag_enabled(name: &str) -> bool {
    match std::env::var(name) {
        Ok(raw) => matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => false,
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = McpArgs::parse();
    let cwd = std::env::current_dir()?;
    // Resolve the instance default once, before serving: --graph >
    // KG_DEFAULT_GRAPH > nearest .kg.toml default_graph. A blank/invalid
    // supplied value or an unreadable config (when consulted) fails startup
    // on stderr instead of silently picking another graph. No existence
    // check: global operations such as graph create must stay possible.
    let env_default_graph = std::env::var("KG_DEFAULT_GRAPH").ok();
    let default_graph =
        kg::resolve_mcp_default_graph(args.graph.as_deref(), env_default_graph.as_deref(), &cwd)?;
    let service = KgMcpServer::new(cwd, default_graph)?;
    let server = service
        .serve((tokio::io::stdin(), tokio::io::stdout()))
        .await?;
    server.waiting().await?;
    Ok(())
}
