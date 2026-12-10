#![allow(
    clippy::needless_borrow,
    clippy::collapsible_match,
    clippy::too_many_arguments
)]

mod access_log;
mod analysis;
pub mod annotate;
mod app;
mod cache_paths;
mod cli;
mod commit;
mod config;
mod event_log;
mod export_html;
mod facts;
mod fault;
mod find_render;
mod fingerprint;
pub mod graph;
mod graph_clusters;
mod graph_diff;
#[cfg(test)]
mod graph_list_render;
mod graph_lock;
mod graph_merge;
mod import_csv;
mod import_markdown;
mod index;
mod init;
mod kg_sidecar;
mod kql;
pub mod mcp;
mod ops;
pub mod output;
pub mod retrieval_eval;
pub mod review;
mod schema;
pub mod scl;
mod scoring;
pub mod search;
mod storage;
mod text_norm;
mod time_util;
mod validate;
mod vectors;

// Re-export the core graph types for embedding (e.g. kg-mcp).
pub use cache_paths::cache_root_for_cwd;
pub use graph::{Edge, EdgeProperties, GraphFile, Metadata, Node, NodeProperties, Note};
pub use graph_lock::acquire_for_graph as acquire_graph_write_lock;
pub use output::FindMode;

// Re-export for tests and cross-module access.
#[cfg_attr(not(test), allow(unused_imports))]
pub(crate) use graph_clusters::{find_latest_score_snapshot, render_clusters};

// Re-export config helpers for MCP server.
pub use config::{resolve_default_graph, resolve_mcp_default_graph};

// Re-export validation constants for schema tools.
pub use validate::{
    EDGE_TYPE_RULES, TYPE_TO_PREFIX, VALID_RELATIONS, VALID_TYPES, ValidationReport,
    canonicalize_node_id_for_type, edge_type_rule, format_edge_source_type_error,
    format_edge_target_type_error, is_valid_node_type, is_valid_relation, normalize_node_id,
    validate_graph,
};

// Re-export BM25 index for embedding and benchmarks.
pub use annotate::{collect_annotations, node_ref, render_annotated_text_with_graph};
pub use index::Bm25Index;

/// Return the upstream SCL help text used by the `kg` MCP contract.
pub fn help_text(domain: &str) -> String {
    match domain {
        "scl" | "script" => "SCL commands:\nfind <query>\nget <id>\nadd <id> --name \"Name\"\nmodify <id> --field value\nremove <id>\nconnect <src> <REL> <dst>\ndisconnect <src> <REL> <dst>\nlist nodes|edges|types|relations|graphs\nstats\nuse <graph>\nstrict".to_owned(),
        "schema" => schema_text(),
        "all" => format!("{}\n\n{}", schema_text(), help_text("scl")),
        _ => format!("Knowledge graph help for `{domain}`. Use `all`, `schema`, or `scl`."),
    }
}

/// Return a deterministic schema reference without duplicating upstream
/// validation constants in the host application.
pub fn schema_text() -> String {
    let node_types = VALID_TYPES.join(", ");
    let relations = VALID_RELATIONS.join(", ");
    format!("Node types: {node_types}\nRelations: {relations}")
}

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use clap::Parser;
use cli::{
    AsOfArgs, BaselineArgs, Cli, Command, DiffAsOfArgs, EdgeCommand, ExportDotArgs,
    ExportGraphmlArgs, ExportMdArgs, ExportMermaidArgs, FindMode as CliFindMode, GraphCommand,
    HistoryArgs, ImportCsvArgs, ImportMarkdownArgs, MergeStrategy, NodeCommand, NoteAddArgs,
    NoteCommand, NoteListArgs, ScoreAllArgs, SplitArgs, TemporalSource, TimelineArgs,
    VectorCommand,
};
use serde::Serialize;
// (graph types are re-exported above)
use storage::{GraphStore, graph_store};

use app::contract::{
    AppError, AppResult, ApplicationResult, CommandId, CommitOutcome, ExecutionOutcome,
    GraphListEntry, GraphListResult, MutationKind, MutationResult, ResultData, Scope,
};
use app::graph_annotate::execute_annotate;
use app::graph_facts::execute_facts;
use app::graph_node_edge::{GraphCommandContext, execute_edge, execute_node};
use app::graph_note::{GraphNoteContext, execute_note};
use app::graph_query_quality::{
    execute_audit, execute_baseline, execute_check, execute_duplicates, execute_edge_gaps,
    execute_kql, execute_list, execute_missing_descriptions, execute_missing_facts,
    execute_quality, execute_quality_typed, execute_review, execute_stats,
};
use app::graph_transfer_temporal::{
    GraphTransferContext, execute_access_log, execute_access_paths, execute_access_stats,
    execute_as_of, execute_diff_as_of, execute_export_dot, execute_export_graphml,
    execute_export_html, execute_export_json, execute_export_md, execute_export_mermaid,
    execute_history, execute_import_csv, execute_import_json, execute_import_markdown,
    execute_split, execute_timeline, execute_vector,
};

use schema::{GraphSchema, SchemaViolation};

// Import extracted module functions.
use graph_clusters::execute_clusters;
use graph_diff::{
    render_graph_diff, render_graph_diff_from_files, render_graph_diff_json,
    render_graph_diff_json_from_files,
};
use graph_merge::merge_graphs;

// Request-scoped event-log decision. Each command resolves `--event-log` and
// the `KG_EVENT_LOG` default once and installs it for the duration of that
// command via a guard; concurrent requests on different threads never observe
// each other's setting, and the process environment is never mutated.
thread_local! {
    static EVENT_LOG_MODE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

struct EventLogGuard(Option<bool>);

impl Drop for EventLogGuard {
    fn drop(&mut self) {
        EVENT_LOG_MODE.with(|mode| mode.set(self.0));
    }
}

fn event_log_env_enabled() -> bool {
    std::env::var("KG_EVENT_LOG")
        .map(|raw| matches!(raw.as_str(), "1" | "true" | "TRUE" | "yes" | "on"))
        .unwrap_or(false)
}

fn install_event_log_mode(cli_switch_enabled: bool) -> EventLogGuard {
    let resolved = cli_switch_enabled || event_log_env_enabled();
    let previous = EVENT_LOG_MODE.with(|mode| mode.replace(Some(resolved)));
    EventLogGuard(previous)
}

fn event_log_enabled() -> bool {
    EVENT_LOG_MODE
        .with(|mode| mode.get())
        .unwrap_or_else(event_log_env_enabled)
}

// ---------------------------------------------------------------------------
// Schema validation helpers
// ---------------------------------------------------------------------------

/// Render the built-in schema reference from validation constants.
fn render_builtin_schema() -> String {
    use crate::validate::{EDGE_TYPE_RULES, TYPE_TO_PREFIX, VALID_RELATIONS, VALID_TYPES};

    let mut lines = Vec::new();

    lines.push("## Node Types".to_string());
    for t in VALID_TYPES {
        let prefix = TYPE_TO_PREFIX
            .iter()
            .find(|(ty, _)| *ty == *t)
            .map(|(_, p)| *p)
            .unwrap_or("-");
        lines.push(format!("- {t} (prefix: {prefix})"));
    }

    lines.push("\n## Relations".to_string());
    for r in VALID_RELATIONS {
        lines.push(format!("- {r}"));
    }

    lines.push("\n## Edge Type Rules".to_string());
    for (relation, src_types, tgt_types) in EDGE_TYPE_RULES {
        let src = if src_types.is_empty() {
            "any".to_string()
        } else {
            src_types.join(", ")
        };
        let tgt = if tgt_types.is_empty() {
            "any".to_string()
        } else {
            tgt_types.join(", ")
        };
        lines.push(format!("- {relation}: {src} -> {tgt}"));
    }

    lines.join("\n")
}

fn format_schema_violations(violations: &[SchemaViolation]) -> String {
    let mut lines = Vec::new();
    lines.push("schema violations:".to_owned());
    for v in violations {
        lines.push(format!("  - {}", v.message));
    }
    lines.join("\n")
}

pub(crate) fn bail_on_schema_violations(violations: &[SchemaViolation]) -> Result<()> {
    if !violations.is_empty() {
        anyhow::bail!("{}", format_schema_violations(violations));
    }
    Ok(())
}

pub fn validate_node_add_with_schema(cwd: &Path, node: &Node) -> Result<()> {
    let schema = discover_graph_schema(cwd)?;
    if let Some(schema) = schema.as_ref() {
        let violations = schema.validate_node_add(node);
        bail_on_schema_violations(&violations)?;
    }
    Ok(())
}

/// Discover `.kg.schema.toml` and fail closed: a schema that exists but cannot
/// be read or parsed is an error, never silently ignored. A schema that is
/// simply absent is fine.
pub(crate) fn discover_graph_schema(cwd: &Path) -> Result<Option<GraphSchema>> {
    let discovered = GraphSchema::discover(cwd).with_context(|| {
        format!(
            "failed to load custom graph schema discovered from {} (looked for .kg.schema.toml)",
            cwd.display()
        )
    })?;
    Ok(discovered.map(|(_path, schema)| schema))
}

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Run kg with CLI arguments, printing the result to stdout.
///
/// This is the main entry point for the kg binary.
pub fn run<I>(args: I, cwd: &Path) -> Result<()>
where
    I: IntoIterator<Item = OsString>,
{
    let rendered = run_args(args, cwd)?;
    if should_colorize_stdout() {
        print!("{}", colorize_cli_output(&rendered));
    } else {
        print!("{rendered}");
    }
    Ok(())
}

fn should_colorize_stdout() -> bool {
    let force = std::env::var("CLICOLOR_FORCE")
        .map(|value| value != "0")
        .unwrap_or(false);
    if force {
        return true;
    }
    if !std::io::stdout().is_terminal() {
        return false;
    }
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    std::env::var("CLICOLOR")
        .map(|value| value != "0")
        .unwrap_or(true)
}

fn colorize_cli_output(rendered: &str) -> String {
    if looks_like_json(rendered) {
        return rendered.to_owned();
    }
    let trailing_newline = rendered.ends_with('\n');
    let mut colored = rendered
        .lines()
        .map(colorize_line)
        .collect::<Vec<_>>()
        .join("\n");
    if trailing_newline {
        colored.push('\n');
    }
    colored
}

fn looks_like_json(rendered: &str) -> bool {
    let trimmed = rendered.trim_start();
    trimmed.starts_with('{') || trimmed.starts_with('[')
}

fn colorize_line(line: &str) -> String {
    const RESET: &str = "\x1b[0m";
    const BOLD_CYAN: &str = "\x1b[1;36m";
    const BOLD_YELLOW: &str = "\x1b[1;33m";
    const BOLD_GREEN: &str = "\x1b[1;32m";
    const BOLD_MAGENTA: &str = "\x1b[1;35m";
    const BLUE: &str = "\x1b[34m";

    if line.starts_with("# ") {
        return format!("{BOLD_CYAN}{line}{RESET}");
    }
    if line.starts_with("? ") {
        return format!("{BOLD_YELLOW}{line}{RESET}");
    }
    if line.starts_with("= ") || line.starts_with("+ ") {
        return format!("{BOLD_GREEN}{line}{RESET}");
    }
    if line.starts_with("score:") {
        return format!("{BOLD_MAGENTA}{line}{RESET}");
    }
    if line.starts_with("-> ") || line.starts_with("<- ") {
        return format!("{BLUE}{line}{RESET}");
    }
    line.to_owned()
}

pub fn format_error_chain(err: &anyhow::Error) -> String {
    let mut rendered = err.to_string();
    let mut causes = err.chain().skip(1).peekable();
    if causes.peek().is_some() {
        rendered.push_str("\ncaused by:");
        for cause in causes {
            let _ = write!(rendered, "\n  - {cause}");
        }
    }
    rendered
}

/// Run kg with CLI arguments, returning the rendered output as a string.
///
/// This is useful for embedding kg in other applications.
pub fn run_args<I>(args: I, cwd: &Path) -> Result<String>
where
    I: IntoIterator<Item = OsString>,
{
    let cli = Cli::parse_from(normalize_args(args));
    let graph_root = default_graph_root(cwd);
    execute_application(cli, cwd, &graph_root)
        .map(|outcome| outcome.rendered)
        .map_err(anyhow::Error::new)
}

/// Run kg with CLI arguments, returning errors as Result instead of exiting.
///
/// Unlike `run_args`, this does not exit on parse errors - it returns them
/// as `Err` results. Useful for testing and embedding scenarios.
pub fn run_args_safe<I>(args: I, cwd: &Path) -> Result<String>
where
    I: IntoIterator<Item = OsString>,
{
    run_typed(args, cwd)
        .map(|outcome| outcome.rendered)
        .map_err(anyhow::Error::new)
}

/// Execute argv through the shared typed boundary.
///
/// CLI `run_args*` wrappers and the MCP script runner both use this path, so
/// parsing, scope and business results have one source of truth.
pub fn run_typed<I>(args: I, cwd: &Path) -> AppResult<ExecutionOutcome>
where
    I: IntoIterator<Item = OsString>,
{
    let cli = Cli::try_parse_from(normalize_args(args)).map_err(|err| {
        let error = AppError::invalid_argument(err.to_string());
        match err.kind() {
            clap::error::ErrorKind::InvalidSubcommand => error.with_reason_recovery(
                crate::app::contract::ErrorReason::UnsupportedCommand,
                crate::app::contract::Recovery::new(
                    crate::app::contract::RecoveryAction::CorrectArguments,
                ),
            ),
            clap::error::ErrorKind::DisplayHelp
            | clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            | clap::error::ErrorKind::DisplayVersion => error,
            _ => error.with_reason_recovery(
                crate::app::contract::ErrorReason::InvalidSyntax,
                crate::app::contract::Recovery::new(
                    crate::app::contract::RecoveryAction::CorrectArguments,
                ),
            ),
        }
    })?;
    run_typed_cli(cli, cwd)
}

/// Execute an already-parsed typed command through the shared application
/// boundary, without argv parsing. Typed front ends (for example the MCP
/// `kg_node_add` adapter) build `Cli` values directly so literal field data
/// never passes through script or shell quoting.
pub(crate) fn run_typed_cli(cli: Cli, cwd: &Path) -> AppResult<ExecutionOutcome> {
    let graph_root = default_graph_root(cwd);
    execute_application(cli, cwd, &graph_root)
}

/// Whether the full argv (program name first) resolves to a graph mutation.
///
/// Used by the MCP script runner to record `not_committed` on pre-commit
/// failures without reclassifying rendered text. A parse failure is treated as
/// a non-mutation; the real parse error reaches the caller untouched.
pub(crate) fn command_is_mutation(argv: &[OsString]) -> bool {
    match Cli::try_parse_from(normalize_args(argv.iter().cloned())) {
        Ok(cli) => match &cli.command {
            Command::Graph { command, .. } => graph_command_mutates(command),
            Command::Create { .. } | Command::Merge { .. } => true,
            _ => false,
        },
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------
// Arg normalisation: `kg fridge ...` -> `kg graph fridge ...`
// ---------------------------------------------------------------------------

fn normalize_args<I>(args: I) -> Vec<OsString>
where
    I: IntoIterator<Item = OsString>,
{
    let collected: Vec<OsString> = args.into_iter().collect();
    if collected.len() <= 1 {
        return collected;
    }
    let first = collected[1].to_string_lossy();
    if first.starts_with('-')
        || first == "init"
        || first == "create"
        || first == "diff"
        || first == "merge"
        || first == "graph"
        || first == "list"
    {
        return collected;
    }
    let mut normalized = Vec::with_capacity(collected.len() + 1);
    normalized.push(collected[0].clone());
    normalized.push(OsString::from("graph"));
    normalized.extend(collected.into_iter().skip(1));
    normalized
}

// ---------------------------------------------------------------------------
// Command dispatch
// ---------------------------------------------------------------------------

fn execute_application(cli: Cli, cwd: &Path, graph_root: &Path) -> AppResult<ExecutionOutcome> {
    let _event_log_guard = install_event_log_mode(cli.event_log);
    let normalized = app::contract::command_id(&cli.command);
    let scope = match &cli.command {
        Command::Graph { graph, .. } => Scope::graph(graph.clone()),
        _ => Scope::global(),
    };
    match cli.command {
        Command::Init(args) => text_outcome(normalized, scope, init::render_init(&args)),
        Command::Create { graph_name } => {
            let store = graph_store(cwd, graph_root, false)?;
            let path = store.create_graph_path(&graph_name);
            let _graph_write_lock = graph_lock::acquire_for_graph(&path)?;
            let path = store.create_graph(&graph_name)?;
            let graph_file = store.load_graph(&path)?.graph;
            let warnings = append_event_after_commit(
                &path,
                "graph.create",
                Some(graph_name.clone()),
                &graph_file,
            )
            .into_iter()
            .collect();
            let data = ResultData::Mutation(
                MutationResult::committed(MutationKind::GraphCreate, Vec::new())
                    .with_target(path.display().to_string())
                    .with_commit(CommitOutcome::with_warnings(warnings)),
            );
            typed_outcome(Some(&graph_file), normalized, scope, data)
        }
        Command::Diff { left, right, json } => {
            let store = graph_store(cwd, graph_root, false)?;
            let rendered = if json {
                render_graph_diff_json(store.as_ref(), &left, &right)?
            } else {
                render_graph_diff(store.as_ref(), &left, &right)?
            };
            text_outcome(normalized, scope, rendered)
        }
        Command::Merge {
            target,
            source,
            strategy,
        } => {
            let store = graph_store(cwd, graph_root, false)?;
            let mutation = merge_graphs(cwd, store.as_ref(), &target, &source, strategy)?;
            typed_outcome(None, normalized, scope, ResultData::Mutation(mutation))
        }
        Command::List(args) => {
            let store = graph_store(cwd, graph_root, false)?;
            let inventory = store
                .list_graphs_with_diagnostics()
                .map_err(|error| AppError::io(format!("{error:#}")))?;
            let graphs = inventory
                .graphs
                .into_iter()
                .map(|(name, path)| GraphListEntry {
                    name,
                    path: path.display().to_string(),
                })
                .collect();
            typed_outcome(
                None,
                normalized,
                scope,
                ResultData::GraphList(GraphListResult {
                    graphs,
                    warnings: inventory.warnings,
                    skipped: inventory.skipped,
                    full: args.full,
                    json: args.json,
                }),
            )
        }
        Command::Graph {
            graph,
            legacy,
            command,
        } => {
            let mutates = graph_command_mutates(&command);
            // An explicitly selected JSON path keeps its format; a named legacy
            // graph migrates only on the next successful mutation.
            let explicit_path = if Path::new(&graph).is_absolute() {
                PathBuf::from(&graph)
            } else {
                cwd.join(&graph)
            };
            let explicit_legacy_path = explicit_path.extension().is_some_and(|ext| ext == "json")
                && explicit_path.is_file();
            let legacy_mode = legacy || (mutates && explicit_legacy_path);
            let store = graph_store(cwd, graph_root, legacy_mode)
                .map_err(|error| AppError::io(format!("{error:#}")))?;
            let mut path = store
                .resolve_graph_path(&graph)
                .map_err(|error| AppError::graph_not_found(format!("{error:#}")))?;
            let mut graph_write_locks = Vec::new();
            if mutates {
                graph_write_locks.push(
                    graph_lock::acquire_for_graph(&path)
                        .map_err(|error| AppError::io(format!("{error:#}")))?,
                );
                // Another writer may have migrated this legacy JSON graph
                // while we waited for the source lock. Continue on the target
                // under its own lock instead of attempting a second migration.
                if !legacy_mode && path.extension().and_then(|ext| ext.to_str()) == Some("json") {
                    let kg_path = path.with_extension("kg");
                    if crate::storage::canonicalize_graph_path(&kg_path, cwd, false)
                        .is_ok_and(|canonical| canonical.exists())
                    {
                        graph_write_locks.push(
                            graph_lock::acquire_for_graph(&kg_path)
                                .map_err(|error| AppError::io(format!("{error:#}")))?,
                        );
                        path = kg_path;
                    }
                }
            }
            let loaded = if mutates {
                store.load_graph_for_mutation(&path)
            } else {
                store.load_graph(&path)
            }
            .map_err(|error| AppError::io(format!("{error:#}")))?;
            let source_fingerprint = loaded.source_fingerprint;
            let path = loaded.path;
            let mut graph_file = loaded.graph;
            // Only mutations need the custom schema: an unreadable schema must
            // fail a write, but it must never make an existing graph unreadable.
            let schema = if mutates {
                discover_graph_schema(cwd)
                    .map_err(|error| AppError::validation(format!("{error:#}")))?
            } else {
                None
            };
            let user_short_uid = config::ensure_user_short_uid(cwd);

            match command {
                GraphCommand::Node { command } => {
                    let data = execute_node(
                        command,
                        GraphCommandContext {
                            graph_name: &graph,
                            path: &path,
                            source_fingerprint: &source_fingerprint,
                            user_short_uid: &user_short_uid,
                            graph_file: &mut graph_file,
                            schema: schema.as_ref(),
                            store: store.as_ref(),
                        },
                    )?;
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::Edge { command } => {
                    let data = execute_edge(
                        command,
                        GraphCommandContext {
                            graph_name: &graph,
                            path: &path,
                            source_fingerprint: &source_fingerprint,
                            user_short_uid: &user_short_uid,
                            graph_file: &mut graph_file,
                            schema: schema.as_ref(),
                            store: store.as_ref(),
                        },
                    )?;
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::Note { command } => {
                    let data = execute_note(
                        command,
                        GraphNoteContext {
                            path: &path,
                            graph_file: &mut graph_file,
                            store: store.as_ref(),
                            schema: schema.as_ref(),
                        },
                    )?;
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::Stats(args) => {
                    let data = execute_stats(&graph_file, &args);
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::Check(args) => {
                    let data = execute_check(&graph_file, cwd, &args);
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::Audit(args) => {
                    let data = execute_audit(&graph_file, cwd, &args);
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::Quality {
                    command: crate::cli::QualityCommand::Review(args),
                } => {
                    let data = execute_review(&graph_file, cwd, &args)?;
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::Quality { command } => {
                    if let Some(data) = execute_quality_typed(&command, &graph_file) {
                        typed_outcome(Some(&graph_file), normalized, scope, data)
                    } else {
                        let rendered = execute_quality(command, &graph_file, cwd)?;
                        text_outcome(normalized, scope, rendered)
                    }
                }
                GraphCommand::Kql(args) => {
                    let data = execute_kql(&graph_file, args)?;
                    typed_outcome(Some(&graph_file), normalized, scope, data)
                }
                GraphCommand::ImportCsv(args) => {
                    let mutation = execute_import_csv(
                        GraphTransferContext {
                            cwd,
                            graph_name: &graph,
                            path: &path,
                            graph_file: &mut graph_file,
                            schema: schema.as_ref(),
                            store: store.as_ref(),
                        },
                        args,
                    )?;
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Mutation(mutation),
                    )
                }
                GraphCommand::ImportMarkdown(args) => {
                    let mutation = execute_import_markdown(
                        GraphTransferContext {
                            cwd,
                            graph_name: &graph,
                            path: &path,
                            graph_file: &mut graph_file,
                            schema: schema.as_ref(),
                            store: store.as_ref(),
                        },
                        args,
                    )?;
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Mutation(mutation),
                    )
                }
                GraphCommand::ImportJson(args) => {
                    let mutation =
                        execute_import_json(&path, &graph, store.as_ref(), schema.as_ref(), args)?;
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Mutation(mutation),
                    )
                }
                GraphCommand::Vector {
                    command: VectorCommand::Import(args),
                } => {
                    let mutation = vector_import(&path, &graph_file, &args)?;
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Mutation(mutation),
                    )
                }
                GraphCommand::Baseline(args) if args.json => {
                    let quality = crate::analysis::compute_quality_snapshot(
                        &graph_file,
                        args.include_features,
                        0.85,
                    );
                    let value = baseline_value(cwd, &graph, &graph_file, &quality, &args)?;
                    let text = format!(
                        "{}\n",
                        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
                    );
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Machine(Box::new(crate::app::contract::MachineResult {
                            value,
                            json: true,
                            text,
                        })),
                    )
                }
                GraphCommand::MissingDescriptions(args) if args.json => {
                    let value = crate::analysis::missing_descriptions_value(&graph_file, &args);
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Machine(Box::new(crate::app::contract::MachineResult {
                            text: serde_json::to_string_pretty(&value).unwrap_or_default(),
                            json: true,
                            value,
                        })),
                    )
                }
                GraphCommand::MissingFacts(args) if args.json => {
                    let value = crate::analysis::missing_facts_value(&graph_file, &args);
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Machine(Box::new(crate::app::contract::MachineResult {
                            text: serde_json::to_string_pretty(&value).unwrap_or_default(),
                            json: true,
                            value,
                        })),
                    )
                }
                GraphCommand::Duplicates(args) if args.json => {
                    let value = crate::analysis::duplicates_value(&graph_file, &args);
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Machine(Box::new(crate::app::contract::MachineResult {
                            text: serde_json::to_string_pretty(&value).unwrap_or_default(),
                            json: true,
                            value,
                        })),
                    )
                }
                GraphCommand::EdgeGaps(args) if args.json => {
                    let value = crate::analysis::edge_gaps_value(&graph_file, &args);
                    typed_outcome(
                        Some(&graph_file),
                        normalized,
                        scope,
                        ResultData::Machine(Box::new(crate::app::contract::MachineResult {
                            text: serde_json::to_string_pretty(&value).unwrap_or_default(),
                            json: true,
                            value,
                        })),
                    )
                }
                other => {
                    let rendered = render_remaining_graph_command(
                        other,
                        &graph,
                        &path,
                        &mut graph_file,
                        cwd,
                        schema.as_ref(),
                        store.as_ref(),
                    )?;
                    text_outcome(normalized, scope, rendered)
                }
            }
        }
    }
}

fn text_outcome(command: CommandId, scope: Scope, rendered: String) -> AppResult<ExecutionOutcome> {
    let result = ApplicationResult::text(command, scope, rendered.clone());
    Ok(ExecutionOutcome { result, rendered })
}

fn typed_outcome(
    graph: Option<&GraphFile>,
    command: CommandId,
    scope: Scope,
    data: ResultData,
) -> AppResult<ExecutionOutcome> {
    let result = ApplicationResult::new(command, scope, data);
    if let Some(commit) = &result.commit {
        for warning in &commit.warnings {
            eprintln!("warning: {}", warning.message);
        }
    }
    let rendered = app::render::render_result(graph, &result);
    Ok(ExecutionOutcome { result, rendered })
}

fn render_remaining_graph_command(
    command: GraphCommand,
    graph: &str,
    path: &Path,
    graph_file: &mut GraphFile,
    cwd: &Path,
    schema: Option<&GraphSchema>,
    store: &dyn GraphStore,
) -> AppResult<String> {
    let rendered = match command {
        GraphCommand::Schema => {
            let schema_str = render_builtin_schema();
            format!(
                "# Schema (global)\n\n{}\n\n= graph '{}': nodes: {}, edges: {}\n",
                schema_str,
                graph,
                graph_file.nodes.len(),
                graph_file.edges.len()
            )
        }
        GraphCommand::List(args) => execute_list(graph_file, &args)?,
        GraphCommand::MissingDescriptions(args) => execute_missing_descriptions(graph_file, &args),
        GraphCommand::MissingFacts(args) => execute_missing_facts(graph_file, &args),
        GraphCommand::Duplicates(args) => execute_duplicates(graph_file, &args),
        GraphCommand::EdgeGaps(args) => execute_edge_gaps(graph_file, &args),
        GraphCommand::Clusters(args) => execute_clusters(graph_file, path, &args)?,
        GraphCommand::ExportHtml(args) => execute_export_html(graph, graph_file, args, path)?,
        GraphCommand::AccessLog(args) => execute_access_log(path, args)?,
        GraphCommand::AccessStats(_) => execute_access_stats(path)?,
        GraphCommand::AccessPaths(args) => execute_access_paths(path, args)?,
        GraphCommand::Annotate(args) => execute_annotate(graph_file, &args),
        GraphCommand::Facts(args) => execute_facts(graph_file, &args),
        GraphCommand::ExportJson(args) => execute_export_json(graph, graph_file, args, path)?,
        GraphCommand::ExportDot(args) => execute_export_dot(graph, graph_file, args, path)?,
        GraphCommand::ExportMermaid(args) => execute_export_mermaid(graph, graph_file, args, path)?,
        GraphCommand::ExportGraphml(args) => execute_export_graphml(graph, graph_file, args, path)?,
        GraphCommand::ExportMd(args) => execute_export_md(
            GraphTransferContext {
                cwd,
                graph_name: graph,
                path,
                graph_file,
                schema,
                store,
            },
            args,
        )?,
        GraphCommand::Split(args) => execute_split(graph, graph_file, args, path)?,
        GraphCommand::Vector { command } => execute_vector(
            GraphTransferContext {
                cwd,
                graph_name: graph,
                path,
                graph_file,
                schema,
                store,
            },
            command,
        )?,
        GraphCommand::AsOf(args) => execute_as_of(path, graph, args)?,
        GraphCommand::History(args) => execute_history(path, graph, args)?,
        GraphCommand::Timeline(args) => execute_timeline(path, graph, args)?,
        GraphCommand::DiffAsOf(args) => execute_diff_as_of(path, graph, args)?,
        GraphCommand::Baseline(args) => execute_baseline(cwd, graph, graph_file, &args)?,
        GraphCommand::ScoreAll(args) => execute_score_all(graph_file, path, &args)?,
        GraphCommand::Node { .. }
        | GraphCommand::Edge { .. }
        | GraphCommand::Note { .. }
        | GraphCommand::Stats(_)
        | GraphCommand::Check(_)
        | GraphCommand::Audit(_)
        | GraphCommand::Kql(_)
        | GraphCommand::ImportCsv(_)
        | GraphCommand::ImportMarkdown(_)
        | GraphCommand::ImportJson(_)
        | GraphCommand::Quality { .. } => {
            unreachable!("typed commands are dispatched before this adapter")
        }
    };
    Ok(rendered)
}

fn graph_command_mutates(command: &GraphCommand) -> bool {
    match command {
        GraphCommand::Node { command } => node_command_mutates(command),
        GraphCommand::Edge { command } => edge_command_mutates(command),
        GraphCommand::Note { command } => note_command_mutates(command),
        GraphCommand::ImportCsv(_)
        | GraphCommand::ImportMarkdown(_)
        | GraphCommand::ImportJson(_)
        | GraphCommand::Vector {
            command: VectorCommand::Import(_),
        } => true,
        GraphCommand::Schema
        | GraphCommand::Stats(_)
        | GraphCommand::Check(_)
        | GraphCommand::Audit(_)
        | GraphCommand::Quality { .. }
        | GraphCommand::MissingDescriptions(_)
        | GraphCommand::MissingFacts(_)
        | GraphCommand::Duplicates(_)
        | GraphCommand::EdgeGaps(_)
        | GraphCommand::Clusters(_)
        | GraphCommand::ExportHtml(_)
        | GraphCommand::AccessLog(_)
        | GraphCommand::AccessStats(_)
        | GraphCommand::List(_)
        | GraphCommand::AccessPaths(_)
        | GraphCommand::Kql(_)
        | GraphCommand::Annotate(_)
        | GraphCommand::Facts(_)
        | GraphCommand::ExportJson(_)
        | GraphCommand::ExportDot(_)
        | GraphCommand::ExportMermaid(_)
        | GraphCommand::ExportGraphml(_)
        | GraphCommand::ExportMd(_)
        | GraphCommand::Split(_)
        | GraphCommand::Vector {
            command: VectorCommand::Stats(_),
        }
        | GraphCommand::AsOf(_)
        | GraphCommand::History(_)
        | GraphCommand::Timeline(_)
        | GraphCommand::DiffAsOf(_)
        | GraphCommand::Baseline(_)
        | GraphCommand::ScoreAll(_) => false,
    }
}

fn execute_score_all(graph: &GraphFile, path: &Path, args: &ScoreAllArgs) -> Result<String> {
    let outcome = scoring::compute_all_pair_scores_to_cache(
        graph,
        path,
        &scoring::ScoreAllConfig {
            min_desc_len: args.min_desc_len,
            desc_weight: args.desc_weight,
            bundle_weight: args.bundle_weight,
            cluster_seed: args.cluster_seed,
            cluster_resolution: args.cluster_resolution,
            membership_top_k: args.membership_top_k,
        },
    )?;

    Ok(format!(
        "= score-all\n- pairs: {}\n- edges: {}\n- clusters: {}\n- output: {}\n",
        outcome.pairs,
        outcome.edges,
        outcome.clusters,
        outcome.path.display()
    ))
}

fn node_command_mutates(command: &NodeCommand) -> bool {
    matches!(
        command,
        NodeCommand::Add(_)
            | NodeCommand::Modify(_)
            | NodeCommand::Rename { .. }
            | NodeCommand::Remove { .. }
    )
}

fn edge_command_mutates(command: &EdgeCommand) -> bool {
    matches!(
        command,
        EdgeCommand::Add(_) | EdgeCommand::AddBatch(_) | EdgeCommand::Remove(_)
    )
}

fn note_command_mutates(command: &NoteCommand) -> bool {
    matches!(command, NoteCommand::Add(_) | NoteCommand::Remove { .. })
}

pub(crate) fn export_graph_as_of(path: &Path, graph: &str, args: &AsOfArgs) -> Result<String> {
    match resolve_temporal_source(path, args.source)? {
        TemporalSource::EventLog => export_graph_as_of_event_log(path, graph, args),
        _ => export_graph_as_of_backups(path, graph, args),
    }
}

fn export_graph_as_of_backups(path: &Path, graph: &str, args: &AsOfArgs) -> Result<String> {
    let backups = list_graph_backups(path)?;
    if backups.is_empty() {
        bail!("no backups found for graph: {graph}");
    }
    let target_ts = args.ts_ms / 1000;
    let mut selected = None;
    for (ts, backup_path) in backups {
        if ts <= target_ts {
            selected = Some((ts, backup_path));
        }
    }
    let Some((ts, backup_path)) = selected else {
        bail!("no backup at or before ts_ms={}", args.ts_ms);
    };

    let output_path = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{graph}.asof.{}.json", args.ts_ms));
    ensure_export_destination_safe(Path::new(&output_path), path)?;
    let raw = read_gz_to_string(&backup_path)?;
    std::fs::write(&output_path, raw)?;
    Ok(format!("+ exported {output_path} (as-of {ts})\n"))
}

fn export_graph_as_of_event_log(path: &Path, graph: &str, args: &AsOfArgs) -> Result<String> {
    let entries = event_log::read_log(path)?;
    if entries.is_empty() {
        bail!("no event log entries found for graph: {graph}");
    }
    let selected = select_event_at_or_before(&entries, args.ts_ms)
        .ok_or_else(|| anyhow!("no event log entry at or before ts_ms={}", args.ts_ms))?;
    let output_path = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{graph}.asof.{}.json", args.ts_ms));
    ensure_export_destination_safe(Path::new(&output_path), path)?;
    let mut snapshot = selected.graph.clone();
    snapshot.refresh_counts();
    let raw = serde_json::to_string_pretty(&snapshot).context("failed to serialize graph")?;
    std::fs::write(&output_path, raw)?;
    Ok(format!(
        "+ exported {output_path} (as-of {})\n",
        selected.ts_ms
    ))
}

fn list_graph_backups(path: &Path) -> Result<Vec<(u64, PathBuf)>> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow!("invalid graph filename"))?;
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("json");
    let prefixes = [format!("{stem}.{ext}.bck."), format!("{stem}.bck.")];
    let suffix = ".gz";

    let mut backups = Vec::new();
    let mut dirs = vec![cache_paths::cache_root_for_graph(path)];
    if let Some(parent) = path.parent() {
        dirs.push(parent.to_path_buf());
    }

    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.ends_with(suffix) {
                continue;
            }
            for prefix in &prefixes {
                if !name.starts_with(prefix) {
                    continue;
                }
                let ts_part = &name[prefix.len()..name.len() - suffix.len()];
                if let Ok(ts) = ts_part.parse::<u64>() {
                    backups.push((ts, entry.path()));
                }
            }
        }
    }
    backups.sort_by_key(|(ts, _)| *ts);
    Ok(backups)
}

fn read_gz_to_string(path: &Path) -> Result<String> {
    use flate2::read::GzDecoder;
    use std::io::Read;

    let data = std::fs::read(path)?;
    let mut decoder = GzDecoder::new(&data[..]);
    let mut out = String::new();
    decoder.read_to_string(&mut out)?;
    Ok(out)
}

pub(crate) fn append_event_snapshot(
    path: &Path,
    action: &str,
    detail: Option<String>,
    graph: &GraphFile,
) -> Result<()> {
    if !event_log_enabled() {
        return Ok(());
    }
    event_log::append_snapshot(path, action, detail, graph)
}

/// Append the post-commit history entry without ever turning a committed
/// mutation into a reported failure: the event log is optional derived data.
///
/// Returns a coded warning when the entry was skipped, so typed mutation
/// results can report it without scraping stderr.
pub(crate) fn append_event_after_commit(
    path: &Path,
    action: &str,
    detail: Option<String>,
    graph: &GraphFile,
) -> Option<crate::app::contract::Warning> {
    let code = crate::app::contract::warning_code::EVENT_LOG;
    if let Some(error) = crate::fault::injected(crate::fault::Seam::EventLog) {
        let warning = crate::app::contract::Warning {
            code: code.to_owned(),
            message: format!(
                "graph {} committed but the event log entry was skipped: {error}",
                path.display()
            ),
        };
        eprintln!("warning: {}", warning.message);
        return Some(warning);
    }
    if let Err(error) = append_event_snapshot(path, action, detail, graph) {
        let warning = crate::app::contract::Warning {
            code: code.to_owned(),
            message: format!(
                "graph {} committed but the event log entry was not written: {error}",
                path.display()
            ),
        };
        eprintln!("warning: {}", warning.message);
        return Some(warning);
    }
    None
}

/// Commit one mutation and attach any post-commit event-log warning to the
/// typed commit outcome, so callers never need to scrape stderr for warnings.
pub(crate) fn commit_with_event(
    store: &dyn GraphStore,
    path: &Path,
    graph: &mut GraphFile,
    schema: Option<&GraphSchema>,
    action: &str,
    detail: Option<String>,
) -> AppResult<crate::app::contract::CommitOutcome> {
    let report = crate::commit::commit_graph(store, path, graph, schema)?;
    let mut commit = report.outcome;
    if let Some(warning) = append_event_after_commit(&report.published_path, action, detail, graph)
    {
        commit.warnings.push(warning);
    }
    Ok(commit)
}

/// Explicit output operations must not overwrite an existing primary graph
/// (`.kg`/`.db`) or the graph they were loaded from with an export format.
pub(crate) fn ensure_export_destination_safe(dest: &Path, source: &Path) -> Result<()> {
    if dest.exists() {
        if dest.is_dir() {
            bail!(
                "export destination is a directory, not a file: {}",
                dest.display()
            );
        }
        if dest
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext == "kg" || ext == "db")
        {
            bail!(
                "refusing to overwrite an existing primary graph: {}",
                dest.display()
            );
        }
        let dest_canonical = std::fs::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf());
        let source_canonical =
            std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
        if dest_canonical == source_canonical {
            bail!(
                "refusing to overwrite the loaded graph with an export: {}",
                dest.display()
            );
        }
    }
    Ok(())
}

fn ensure_export_directory_safe(dest: &Path, source: &Path) -> Result<()> {
    if dest.exists() && !dest.is_dir() {
        bail!("export destination is not a directory: {}", dest.display());
    }
    if dest.is_dir() {
        for entry in std::fs::read_dir(dest)? {
            let path = entry?.path();
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext == "kg" || ext == "db")
            {
                bail!(
                    "refusing to export into a directory containing a primary graph: {}",
                    path.display()
                );
            }
        }
    }
    let dest_canonical = std::fs::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf());
    let source_parent = source
        .parent()
        .map(|parent| std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf()));
    if source_parent.as_deref() == Some(dest_canonical.as_path()) {
        bail!(
            "refusing to export into the directory holding the loaded graph: {}",
            dest.display()
        );
    }
    Ok(())
}

pub(crate) fn export_graph_json(
    graph: &str,
    graph_file: &GraphFile,
    output: Option<&str>,
    source_path: &Path,
) -> Result<String> {
    let output_path = output
        .map(|value| value.to_owned())
        .unwrap_or_else(|| format!("{graph}.export.json"));
    ensure_export_destination_safe(Path::new(&output_path), source_path)?;
    let raw = serde_json::to_string_pretty(graph_file).context("failed to serialize graph")?;
    std::fs::write(&output_path, raw)?;
    Ok(format!("+ exported {output_path}\n"))
}

pub(crate) fn import_graph_json(
    path: &Path,
    graph: &str,
    input: &str,
    store: &dyn GraphStore,
    schema: Option<&GraphSchema>,
) -> AppResult<crate::app::contract::MutationResult> {
    let raw = std::fs::read_to_string(input)
        .map_err(|error| AppError::io(format!("failed to read import file: {input}: {error}")))?;
    let mut imported: GraphFile = serde_json::from_str(&raw)
        .map_err(|error| AppError::invalid_argument(format!("invalid JSON: {input}: {error}")))?;
    imported.metadata.name = graph.to_owned();
    imported.refresh_counts();
    let total = imported.nodes.len() + imported.edges.len() + imported.notes.len();
    let commit = commit_with_event(
        store,
        path,
        &mut imported,
        schema,
        "graph.import",
        Some(input.to_owned()),
    )?;
    Ok(crate::app::contract::MutationResult::committed(
        crate::app::contract::MutationKind::ImportJson,
        Vec::new(),
    )
    .with_target(graph.to_owned())
    .with_counts(crate::app::contract::MutationCounts {
        total,
        ..Default::default()
    })
    .with_commit(commit))
}

pub(crate) fn import_graph_csv(
    path: &Path,
    graph: &str,
    graph_file: &mut GraphFile,
    store: &dyn GraphStore,
    args: &ImportCsvArgs,
    schema: Option<&GraphSchema>,
) -> AppResult<crate::app::contract::MutationResult> {
    if args.nodes.is_none() && args.edges.is_none() && args.notes.is_none() {
        return Err(AppError::invalid_argument(
            "expected at least one of --nodes/--edges/--notes",
        ));
    }
    let strategy = match args.strategy {
        MergeStrategy::PreferNew => import_csv::CsvStrategy::PreferNew,
        MergeStrategy::PreferOld => import_csv::CsvStrategy::PreferOld,
    };
    let summary = import_csv::import_csv_into_graph(
        graph_file,
        import_csv::CsvImportArgs {
            nodes_path: args.nodes.as_deref(),
            edges_path: args.edges.as_deref(),
            notes_path: args.notes.as_deref(),
            strategy,
        },
    )
    .map_err(|error| AppError::invalid_argument(format!("{error:#}")))?;
    let commit = commit_with_event(store, path, graph_file, schema, "graph.import-csv", None)?;
    Ok(crate::app::contract::MutationResult::committed(
        crate::app::contract::MutationKind::ImportCsv,
        Vec::new(),
    )
    .with_target(graph.to_owned())
    .with_counts(import_counts(&summary))
    .with_commit(commit))
}

pub(crate) fn import_graph_markdown(
    path: &Path,
    graph: &str,
    graph_file: &mut GraphFile,
    store: &dyn GraphStore,
    args: &ImportMarkdownArgs,
    schema: Option<&GraphSchema>,
) -> AppResult<crate::app::contract::MutationResult> {
    let strategy = match args.strategy {
        MergeStrategy::PreferNew => import_markdown::MarkdownStrategy::PreferNew,
        MergeStrategy::PreferOld => import_markdown::MarkdownStrategy::PreferOld,
    };
    let summary = import_markdown::import_markdown_into_graph(
        graph_file,
        import_markdown::MarkdownImportArgs {
            path: &args.path,
            notes_as_nodes: args.notes_as_nodes,
            strategy,
        },
    )
    .map_err(|error| AppError::invalid_argument(format!("{error:#}")))?;
    let commit = commit_with_event(
        store,
        path,
        graph_file,
        schema,
        "graph.import-md",
        Some(args.path.clone()),
    )?;
    Ok(crate::app::contract::MutationResult::committed(
        crate::app::contract::MutationKind::ImportMarkdown,
        Vec::new(),
    )
    .with_target(graph.to_owned())
    .with_counts(import_counts(&summary))
    .with_commit(commit))
}

fn import_counts(summary: &import_csv::CsvImportSummary) -> crate::app::contract::MutationCounts {
    crate::app::contract::MutationCounts {
        added: summary.nodes_added + summary.edges_added + summary.notes_added,
        updated: summary.nodes_updated + summary.edges_updated + summary.notes_updated,
        skipped: summary.nodes_skipped + summary.edges_skipped + summary.notes_skipped,
        total: summary.nodes_added
            + summary.nodes_updated
            + summary.edges_added
            + summary.edges_updated
            + summary.notes_added
            + summary.notes_updated,
    }
}

pub(crate) fn export_graph_dot(
    graph: &str,
    graph_file: &GraphFile,
    args: &ExportDotArgs,
    source_path: &Path,
) -> Result<String> {
    let output_path = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{graph}.dot"));
    ensure_export_destination_safe(Path::new(&output_path), source_path)?;
    let (nodes, edges) = select_subgraph(
        graph_file,
        args.focus.as_deref(),
        args.depth,
        &args.node_types,
    )?;
    let mut lines = Vec::new();
    lines.push("digraph kg {".to_owned());
    for node in &nodes {
        let label = format!("{}\\n{}", node.id, node.name);
        lines.push(format!(
            "  \"{}\" [label=\"{}\"];",
            escape_dot(&node.id),
            escape_dot(&label)
        ));
    }
    for edge in &edges {
        lines.push(format!(
            "  \"{}\" -> \"{}\" [label=\"{}\"];",
            escape_dot(&edge.source_id),
            escape_dot(&edge.target_id),
            escape_dot(&edge.relation)
        ));
    }
    lines.push("}".to_owned());
    std::fs::write(&output_path, format!("{}\n", lines.join("\n")))?;
    Ok(format!("+ exported {output_path}\n"))
}

pub(crate) fn export_graph_mermaid(
    graph: &str,
    graph_file: &GraphFile,
    args: &ExportMermaidArgs,
    source_path: &Path,
) -> Result<String> {
    let output_path = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{graph}.mmd"));
    ensure_export_destination_safe(Path::new(&output_path), source_path)?;
    let (nodes, edges) = select_subgraph(
        graph_file,
        args.focus.as_deref(),
        args.depth,
        &args.node_types,
    )?;
    let mut lines = Vec::new();
    lines.push("graph TD".to_owned());
    for node in &nodes {
        let label = format!("{}\\n{}", node.id, node.name);
        lines.push(format!(
            "  {}[\"{}\"]",
            sanitize_mermaid_id(&node.id),
            escape_mermaid(&label)
        ));
    }
    for edge in &edges {
        lines.push(format!(
            "  {} -- \"{}\" --> {}",
            sanitize_mermaid_id(&edge.source_id),
            escape_mermaid(&edge.relation),
            sanitize_mermaid_id(&edge.target_id)
        ));
    }
    std::fs::write(&output_path, format!("{}\n", lines.join("\n")))?;
    Ok(format!("+ exported {output_path}\n"))
}

pub(crate) fn export_graph_graphml(
    graph: &str,
    graph_file: &GraphFile,
    args: &ExportGraphmlArgs,
    source_path: &Path,
) -> Result<String> {
    let output_path = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{graph}.graphml"));
    ensure_export_destination_safe(Path::new(&output_path), source_path)?;
    let (nodes, edges) = select_subgraph(
        graph_file,
        args.focus.as_deref(),
        args.depth,
        &args.node_types,
    )?;

    let mut lines = Vec::new();
    lines.push(r#"<?xml version="1.0" encoding="UTF-8"?>"#.to_string());
    lines.push(r#"<graphml xmlns="http://graphml.graphdrawing.org/xmlns" "#.to_string());
    lines.push(r#"  xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#.to_string());
    lines.push(r#"  xsi:schemaLocation="http://graphml.graphdrawing.org/xmlns"#.to_string());
    lines.push(r#"  http://graphml.graphdrawing.org/xmlns/1.0/graphml.xsd">"#.to_string());
    lines.push(r#"  <key id="d0" for="node" attr.name="name" attr.type="string"/>"#.to_string());
    lines.push(r#"  <key id="d1" for="node" attr.name="type" attr.type="string"/>"#.to_string());
    lines.push(
        r#"  <key id="d2" for="node" attr.name="description" attr.type="string"/>"#.to_string(),
    );
    lines
        .push(r#"  <key id="d3" for="edge" attr.name="relation" attr.type="string"/>"#.to_string());
    lines.push(r#"  <key id="d4" for="edge" attr.name="detail" attr.type="string"/>"#.to_string());
    lines.push(format!(
        r#"  <graph id="{}" edgedefault="directed">"#,
        escape_xml(graph)
    ));

    for node in &nodes {
        lines.push(format!(r#"    <node id="{}">"#, escape_xml(&node.id)));
        lines.push(format!(
            r#"      <data key="d0">{}</data>"#,
            escape_xml(&node.name)
        ));
        lines.push(format!(
            r#"      <data key="d1">{}</data>"#,
            escape_xml(&node.r#type)
        ));
        lines.push(format!(
            r#"      <data key="d2">{}</data>"#,
            escape_xml(&node.properties.description)
        ));
        lines.push("    </node>".to_string());
    }

    for edge in &edges {
        lines.push(format!(
            r#"    <edge source="{}" target="{}">"#,
            escape_xml(&edge.source_id),
            escape_xml(&edge.target_id)
        ));
        lines.push(format!(
            r#"      <data key="d3">{}</data>"#,
            escape_xml(&edge.relation)
        ));
        lines.push(format!(
            r#"      <data key="d4">{}</data>"#,
            escape_xml(&edge.properties.detail)
        ));
        lines.push("    </edge>".to_string());
    }

    lines.push("  </graph>".to_string());
    lines.push("</graphml>".to_string());

    std::fs::write(&output_path, lines.join("\n"))?;
    Ok(format!("+ exported {output_path}\n"))
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn export_graph_md(
    graph: &str,
    graph_file: &GraphFile,
    args: &ExportMdArgs,
    _cwd: &Path,
    source_path: &Path,
) -> Result<String> {
    let output_dir = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{}-md", graph));
    ensure_export_directory_safe(Path::new(&output_dir), source_path)?;

    let (nodes, edges) = select_subgraph(
        graph_file,
        args.focus.as_deref(),
        args.depth,
        &args.node_types,
    )?;

    std::fs::create_dir_all(&output_dir)?;

    let mut index_lines = format!("# {}\n\nNodes: {}\n\n## Index\n", graph, nodes.len());

    for node in &nodes {
        let safe_name = sanitize_filename(&node.id);
        let filename = format!("{}.md", safe_name);
        let filepath = Path::new(&output_dir).join(&filename);

        let mut content = String::new();
        content.push_str(&format!("# {}\n\n", node.name));
        content.push_str(&format!("**ID:** `{}`\n\n", node.id));
        content.push_str(&format!("**Type:** {}\n\n", node.r#type));

        if !node.properties.description.is_empty() {
            content.push_str(&format!(
                "## Description\n\n{}\n\n",
                node.properties.description
            ));
        }

        if !node.properties.key_facts.is_empty() {
            content.push_str("## Facts\n\n");
            for fact in &node.properties.key_facts {
                content.push_str(&format!("- {}\n", fact));
            }
            content.push('\n');
        }

        if !node.properties.alias.is_empty() {
            content.push_str(&format!(
                "**Aliases:** {}\n\n",
                node.properties.alias.join(", ")
            ));
        }

        content.push_str("## Relations\n\n");
        for edge in &edges {
            if edge.source_id == node.id {
                content.push_str(&format!(
                    "- [[{}]] --({})--> [[{}]]\n",
                    node.id, edge.relation, edge.target_id
                ));
            } else if edge.target_id == node.id {
                content.push_str(&format!(
                    "- [[{}]] <--({})-- [[{}]]\n",
                    edge.source_id, edge.relation, node.id
                ));
            }
        }
        content.push('\n');

        content.push_str("## Backlinks\n\n");
        let backlinks: Vec<_> = edges.iter().filter(|e| e.target_id == node.id).collect();
        if backlinks.is_empty() {
            content.push_str("_No backlinks_\n");
        } else {
            for edge in backlinks {
                content.push_str(&format!("- [[{}]] ({})\n", edge.source_id, edge.relation));
            }
        }

        std::fs::write(&filepath, content)?;

        index_lines.push_str(&format!(
            "- [[{}]] - {} [{}]\n",
            node.id, node.name, node.r#type
        ));
    }

    std::fs::write(Path::new(&output_dir).join("index.md"), index_lines)?;

    Ok(format!(
        "+ exported {}/ ({} nodes)\n",
        output_dir,
        nodes.len()
    ))
}

fn sanitize_filename(name: &str) -> String {
    name.replace([':', '/', '\\', ' '], "_").replace('&', "and")
}

pub(crate) fn split_graph(
    graph: &str,
    graph_file: &GraphFile,
    args: &SplitArgs,
    source_path: &Path,
) -> Result<String> {
    let output_dir = args
        .output
        .clone()
        .unwrap_or_else(|| format!("{}-split", graph));
    ensure_export_directory_safe(Path::new(&output_dir), source_path)?;

    let nodes_dir = Path::new(&output_dir).join("nodes");
    let edges_dir = Path::new(&output_dir).join("edges");
    let notes_dir = Path::new(&output_dir).join("notes");
    let meta_dir = Path::new(&output_dir).join("metadata");

    std::fs::create_dir_all(&nodes_dir)?;
    std::fs::create_dir_all(&edges_dir)?;
    std::fs::create_dir_all(&notes_dir)?;
    std::fs::create_dir_all(&meta_dir)?;

    let meta_json = serde_json::to_string_pretty(&graph_file.metadata)?;
    std::fs::write(meta_dir.join("metadata.json"), meta_json)?;

    let mut node_count = 0;
    for node in &graph_file.nodes {
        let safe_id = sanitize_filename(&node.id);
        let filepath = nodes_dir.join(format!("{}.json", safe_id));
        let node_json = serde_json::to_string_pretty(node)?;
        std::fs::write(filepath, node_json)?;
        node_count += 1;
    }

    let mut edge_count = 0;
    for edge in &graph_file.edges {
        let edge_key = format!(
            "{}___{}___{}",
            sanitize_filename(&edge.source_id),
            sanitize_filename(&edge.relation),
            sanitize_filename(&edge.target_id)
        );
        let filepath = edges_dir.join(format!("{}.json", edge_key));
        let edge_json = serde_json::to_string_pretty(edge)?;
        std::fs::write(filepath, edge_json)?;
        edge_count += 1;
    }

    let mut note_count = 0;
    for note in &graph_file.notes {
        let safe_id = sanitize_filename(&note.id);
        let filepath = notes_dir.join(format!("{}.json", safe_id));
        let note_json = serde_json::to_string_pretty(note)?;
        std::fs::write(filepath, note_json)?;
        note_count += 1;
    }

    let manifest = format!(
        r#"# {} Split Manifest

This directory contains a git-friendly split representation of the graph.

## Structure

- `metadata/metadata.json` - Graph metadata
- `nodes/` - One JSON file per node (filename = sanitized node id)
- `edges/` - One JSON file per edge (filename = source___relation___target)
- `notes/` - One JSON file per note

## Stats

- Nodes: {}
- Edges: {}
- Notes: {}

## Usage

To reassemble into a single JSON file, use `kg {} import-json`.
"#,
        graph, node_count, edge_count, note_count, graph
    );
    std::fs::write(Path::new(&output_dir).join("MANIFEST.md"), manifest)?;

    Ok(format!(
        "+ split {} into {}/ (nodes: {}, edges: {}, notes: {})\n",
        graph, output_dir, node_count, edge_count, note_count
    ))
}

fn select_subgraph<'a>(
    graph_file: &'a GraphFile,
    focus: Option<&'a str>,
    depth: usize,
    node_types: &'a [String],
) -> Result<(Vec<&'a Node>, Vec<&'a Edge>)> {
    use std::collections::{HashSet, VecDeque};

    let mut selected: HashSet<String> = HashSet::new();
    if let Some(focus_id) = focus {
        if graph_file.node_by_id(focus_id).is_none() {
            bail!("focus node not found: {focus_id}");
        }
        selected.insert(focus_id.to_owned());
        let mut frontier = VecDeque::new();
        frontier.push_back((focus_id.to_owned(), 0usize));
        while let Some((current, dist)) = frontier.pop_front() {
            if dist >= depth {
                continue;
            }
            for edge in &graph_file.edges {
                let next = if edge.source_id == current {
                    Some(edge.target_id.clone())
                } else if edge.target_id == current {
                    Some(edge.source_id.clone())
                } else {
                    None
                };
                if let Some(next_id) = next
                    && selected.insert(next_id.clone())
                {
                    frontier.push_back((next_id, dist + 1));
                }
            }
        }
    } else {
        for node in &graph_file.nodes {
            selected.insert(node.id.clone());
        }
    }

    let type_filter: Vec<String> = node_types.iter().map(|t| t.to_lowercase()).collect();
    let has_filter = !type_filter.is_empty();
    let mut nodes: Vec<&Node> = graph_file
        .nodes
        .iter()
        .filter(|node| selected.contains(&node.id))
        .filter(|node| {
            if let Some(focus_id) = focus
                && node.id == focus_id
            {
                return true;
            }
            !has_filter || type_filter.contains(&node.r#type.to_lowercase())
        })
        .collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));

    let node_set: HashSet<String> = nodes.iter().map(|node| node.id.clone()).collect();
    let mut edges: Vec<&Edge> = graph_file
        .edges
        .iter()
        .filter(|edge| node_set.contains(&edge.source_id) && node_set.contains(&edge.target_id))
        .collect();
    edges.sort_by(|a, b| {
        a.source_id
            .cmp(&b.source_id)
            .then_with(|| a.relation.cmp(&b.relation))
            .then_with(|| a.target_id.cmp(&b.target_id))
    });

    Ok((nodes, edges))
}

fn escape_dot(value: &str) -> String {
    value.replace('"', "\\\"").replace('\n', "\\n")
}

fn escape_mermaid(value: &str) -> String {
    value.replace('"', "\\\"").replace('\n', "\\n")
}

fn sanitize_mermaid_id(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "node".to_owned()
    } else {
        out
    }
}

pub(crate) fn render_graph_history(path: &Path, graph: &str, args: &HistoryArgs) -> Result<String> {
    let backups = list_graph_backups(path)?;
    let total = backups.len();
    let snapshots: Vec<(u64, PathBuf)> = backups.into_iter().rev().take(args.limit).collect();

    if args.json {
        let payload = GraphHistoryResponse {
            graph: graph.to_owned(),
            total,
            snapshots: snapshots
                .iter()
                .map(|(ts, backup_path)| GraphHistorySnapshot {
                    ts: *ts,
                    path: backup_path.display().to_string(),
                })
                .collect(),
        };
        let rendered =
            serde_json::to_string_pretty(&payload).context("failed to render history as JSON")?;
        return Ok(format!("{rendered}\n"));
    }

    let mut lines = vec![format!("= history {graph} ({total})")];
    for (ts, backup_path) in snapshots {
        lines.push(format!("- {ts} | {}", backup_path.display()));
    }
    Ok(format!("{}\n", lines.join("\n")))
}

pub(crate) fn render_graph_timeline(
    path: &Path,
    graph: &str,
    args: &TimelineArgs,
) -> Result<String> {
    let entries = event_log::read_log(path)?;
    let total = entries.len();
    let filtered: Vec<&event_log::EventLogEntry> = entries
        .iter()
        .filter(|entry| {
            let after_since = args
                .since_ts_ms
                .map(|since| entry.ts_ms >= since)
                .unwrap_or(true);
            let before_until = args
                .until_ts_ms
                .map(|until| entry.ts_ms <= until)
                .unwrap_or(true);
            after_since && before_until
        })
        .collect();
    let recent: Vec<&event_log::EventLogEntry> =
        filtered.into_iter().rev().take(args.limit).collect();

    if args.json {
        let payload = GraphTimelineResponse {
            graph: graph.to_owned(),
            total,
            filtered: recent.len(),
            since_ts_ms: args.since_ts_ms,
            until_ts_ms: args.until_ts_ms,
            entries: recent
                .iter()
                .map(|entry| GraphTimelineEntry {
                    ts_ms: entry.ts_ms,
                    action: entry.action.clone(),
                    detail: entry.detail.clone(),
                    node_count: entry.graph.nodes.len(),
                    edge_count: entry.graph.edges.len(),
                    note_count: entry.graph.notes.len(),
                })
                .collect(),
        };
        let rendered =
            serde_json::to_string_pretty(&payload).context("failed to render timeline as JSON")?;
        return Ok(format!("{rendered}\n"));
    }

    let mut lines = vec![format!("= timeline {graph} ({total})")];
    if args.since_ts_ms.is_some() || args.until_ts_ms.is_some() {
        lines.push(format!(
            "range: {} -> {}",
            args.since_ts_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-inf".to_owned()),
            args.until_ts_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "+inf".to_owned())
        ));
        lines.push(format!("showing: {}", recent.len()));
    }
    for entry in recent {
        let detail = entry
            .detail
            .as_deref()
            .map(|value| format!(" | {value}"))
            .unwrap_or_default();
        lines.push(format!(
            "- {} | {}{} | nodes: {} | edges: {} | notes: {}",
            entry.ts_ms,
            entry.action,
            detail,
            entry.graph.nodes.len(),
            entry.graph.edges.len(),
            entry.graph.notes.len()
        ));
    }
    Ok(format!("{}\n", lines.join("\n")))
}

#[derive(Debug, Serialize)]
struct GraphHistorySnapshot {
    ts: u64,
    path: String,
}

#[derive(Debug, Serialize)]
struct GraphHistoryResponse {
    graph: String,
    total: usize,
    snapshots: Vec<GraphHistorySnapshot>,
}

#[derive(Debug, Serialize)]
struct GraphTimelineEntry {
    ts_ms: u64,
    action: String,
    detail: Option<String>,
    node_count: usize,
    edge_count: usize,
    note_count: usize,
}

#[derive(Debug, Serialize)]
struct GraphTimelineResponse {
    graph: String,
    total: usize,
    filtered: usize,
    since_ts_ms: Option<u64>,
    until_ts_ms: Option<u64>,
    entries: Vec<GraphTimelineEntry>,
}

pub(crate) fn render_graph_diff_as_of(
    path: &Path,
    graph: &str,
    args: &DiffAsOfArgs,
) -> Result<String> {
    match resolve_temporal_source(path, args.source)? {
        TemporalSource::EventLog => render_graph_diff_as_of_event_log(path, graph, args),
        _ => render_graph_diff_as_of_backups(path, graph, args),
    }
}

pub(crate) fn render_graph_diff_as_of_json(
    path: &Path,
    graph: &str,
    args: &DiffAsOfArgs,
) -> Result<String> {
    match resolve_temporal_source(path, args.source)? {
        TemporalSource::EventLog => render_graph_diff_as_of_event_log_json(path, graph, args),
        _ => render_graph_diff_as_of_backups_json(path, graph, args),
    }
}

fn render_graph_diff_as_of_backups(
    path: &Path,
    graph: &str,
    args: &DiffAsOfArgs,
) -> Result<String> {
    let backups = list_graph_backups(path)?;
    if backups.is_empty() {
        bail!("no backups found for graph: {graph}");
    }
    let from_ts = args.from_ts_ms / 1000;
    let to_ts = args.to_ts_ms / 1000;
    let from_backup = select_backup_at_or_before(&backups, from_ts)
        .ok_or_else(|| anyhow!("no backup at or before from_ts_ms={}", args.from_ts_ms))?;
    let to_backup = select_backup_at_or_before(&backups, to_ts)
        .ok_or_else(|| anyhow!("no backup at or before to_ts_ms={}", args.to_ts_ms))?;

    let from_graph = load_graph_from_backup(&from_backup.1)?;
    let to_graph = load_graph_from_backup(&to_backup.1)?;
    let left_label = format!("{graph}@{}", args.from_ts_ms);
    let right_label = format!("{graph}@{}", args.to_ts_ms);
    Ok(render_graph_diff_from_files(
        &left_label,
        &right_label,
        &from_graph,
        &to_graph,
    ))
}

fn render_graph_diff_as_of_backups_json(
    path: &Path,
    graph: &str,
    args: &DiffAsOfArgs,
) -> Result<String> {
    let backups = list_graph_backups(path)?;
    if backups.is_empty() {
        bail!("no backups found for graph: {graph}");
    }
    let from_ts = args.from_ts_ms / 1000;
    let to_ts = args.to_ts_ms / 1000;
    let from_backup = select_backup_at_or_before(&backups, from_ts)
        .ok_or_else(|| anyhow!("no backup at or before from_ts_ms={}", args.from_ts_ms))?;
    let to_backup = select_backup_at_or_before(&backups, to_ts)
        .ok_or_else(|| anyhow!("no backup at or before to_ts_ms={}", args.to_ts_ms))?;

    let from_graph = load_graph_from_backup(&from_backup.1)?;
    let to_graph = load_graph_from_backup(&to_backup.1)?;
    let left_label = format!("{graph}@{}", args.from_ts_ms);
    let right_label = format!("{graph}@{}", args.to_ts_ms);
    Ok(render_graph_diff_json_from_files(
        &left_label,
        &right_label,
        &from_graph,
        &to_graph,
    ))
}

fn render_graph_diff_as_of_event_log(
    path: &Path,
    graph: &str,
    args: &DiffAsOfArgs,
) -> Result<String> {
    let entries = event_log::read_log(path)?;
    if entries.is_empty() {
        bail!("no event log entries found for graph: {graph}");
    }
    let from_entry = select_event_at_or_before(&entries, args.from_ts_ms).ok_or_else(|| {
        anyhow!(
            "no event log entry at or before from_ts_ms={}",
            args.from_ts_ms
        )
    })?;
    let to_entry = select_event_at_or_before(&entries, args.to_ts_ms)
        .ok_or_else(|| anyhow!("no event log entry at or before to_ts_ms={}", args.to_ts_ms))?;

    let left_label = format!("{graph}@{}", args.from_ts_ms);
    let right_label = format!("{graph}@{}", args.to_ts_ms);
    Ok(render_graph_diff_from_files(
        &left_label,
        &right_label,
        &from_entry.graph,
        &to_entry.graph,
    ))
}

fn render_graph_diff_as_of_event_log_json(
    path: &Path,
    graph: &str,
    args: &DiffAsOfArgs,
) -> Result<String> {
    let entries = event_log::read_log(path)?;
    if entries.is_empty() {
        bail!("no event log entries found for graph: {graph}");
    }
    let from_entry = select_event_at_or_before(&entries, args.from_ts_ms).ok_or_else(|| {
        anyhow!(
            "no event log entry at or before from_ts_ms={}",
            args.from_ts_ms
        )
    })?;
    let to_entry = select_event_at_or_before(&entries, args.to_ts_ms)
        .ok_or_else(|| anyhow!("no event log entry at or before to_ts_ms={}", args.to_ts_ms))?;

    let left_label = format!("{graph}@{}", args.from_ts_ms);
    let right_label = format!("{graph}@{}", args.to_ts_ms);
    Ok(render_graph_diff_json_from_files(
        &left_label,
        &right_label,
        &from_entry.graph,
        &to_entry.graph,
    ))
}

fn resolve_temporal_source(path: &Path, source: TemporalSource) -> Result<TemporalSource> {
    if matches!(source, TemporalSource::Auto) {
        let has_events = event_log::has_log(path);
        return Ok(if has_events {
            TemporalSource::EventLog
        } else {
            TemporalSource::Backups
        });
    }
    Ok(source)
}

fn select_event_at_or_before(
    entries: &[event_log::EventLogEntry],
    target_ts_ms: u64,
) -> Option<&event_log::EventLogEntry> {
    let mut selected = None;
    for entry in entries {
        if entry.ts_ms <= target_ts_ms {
            selected = Some(entry);
        }
    }
    selected
}

fn select_backup_at_or_before(
    backups: &[(u64, PathBuf)],
    target_ts: u64,
) -> Option<(u64, PathBuf)> {
    let mut selected = None;
    for (ts, path) in backups {
        if *ts <= target_ts {
            selected = Some((*ts, path.clone()));
        }
    }
    selected
}

fn load_graph_from_backup(path: &Path) -> Result<GraphFile> {
    let raw = read_gz_to_string(path)?;
    let graph: GraphFile = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse backup: {}", path.display()))?;
    Ok(graph)
}

pub(crate) fn render_note_list(graph: &GraphFile, args: &NoteListArgs) -> String {
    let mut notes: Vec<&Note> = graph
        .notes
        .iter()
        .filter(|note| args.node.as_ref().is_none_or(|node| note.node_id == *node))
        .collect();

    notes.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });

    let total = notes.len();
    let visible: Vec<&Note> = notes.into_iter().take(args.limit).collect();

    let mut lines = vec![format!("= notes ({total})")];
    for note in &visible {
        let mut line = format!(
            "- {} | {} | {} | {}",
            note.id,
            note.node_id,
            note.created_at,
            truncate_note(&escape_cli_text(&note.body), 80)
        );
        if !note.tags.is_empty() {
            line.push_str(" | tags: ");
            line.push_str(
                &note
                    .tags
                    .iter()
                    .map(|tag| escape_cli_text(tag))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        if !note.author.is_empty() {
            line.push_str(" | by: ");
            line.push_str(&escape_cli_text(&note.author));
        }
        lines.push(line);
    }
    let omitted = total.saturating_sub(visible.len());
    if omitted > 0 {
        lines.push(format!("... {omitted} more notes omitted"));
    }

    format!("{}\n", lines.join("\n"))
}

pub(crate) fn build_note(
    graph: &GraphFile,
    args: NoteAddArgs,
) -> crate::app::contract::AppResult<Note> {
    if graph.node_by_id(&args.node_id).is_none() {
        return Err(crate::app::contract::AppError::node_not_found(format!(
            "node not found: {}",
            args.node_id
        )));
    }
    let ts = now_ms();
    let id = args.id.unwrap_or_else(|| format!("note:{ts}"));
    let created_at = args.created_at.unwrap_or_else(|| ts.to_string());
    Ok(Note {
        id,
        node_id: args.node_id,
        body: args.text,
        tags: args.tag,
        author: args.author.unwrap_or_default(),
        created_at,
        provenance: args.provenance.unwrap_or_default(),
        source_files: args.source,
    })
}

fn truncate_note(value: &str, max_len: usize) -> String {
    let char_count = value.chars().count();
    if char_count <= max_len {
        return value.to_owned();
    }
    let truncated: String = value.chars().take(max_len.saturating_sub(3)).collect();
    format!("{truncated}...")
}

fn escape_cli_text(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

fn now_ms() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub(crate) fn map_find_mode(mode: CliFindMode) -> output::FindMode {
    match mode {
        CliFindMode::Fuzzy => output::FindMode::Fuzzy,
        CliFindMode::Bm25 => output::FindMode::Bm25,
        CliFindMode::Hybrid => output::FindMode::Hybrid,
        CliFindMode::Vector => output::FindMode::Fuzzy,
    }
}

pub(crate) fn vector_import(
    path: &Path,
    graph_file: &GraphFile,
    args: &crate::cli::VectorImportArgs,
) -> AppResult<crate::app::contract::MutationResult> {
    let vector_path = path
        .parent()
        .map(|p| p.join(".kg.vectors.json"))
        .unwrap_or_else(|| PathBuf::from(".kg.vectors.json"));
    let store = vectors::VectorStore::import_jsonl(std::path::Path::new(&args.input), graph_file)
        .map_err(|error| AppError::invalid_argument(format!("{error:#}")))?;
    store
        .save(&vector_path)
        .map_err(|error| AppError::io(format!("{error:#}")))?;
    Ok(crate::app::contract::MutationResult::committed(
        crate::app::contract::MutationKind::VectorImport,
        Vec::new(),
    )
    .with_target(vector_path.display().to_string())
    .with_counts(crate::app::contract::MutationCounts {
        total: store.vectors.len(),
        ..Default::default()
    }))
}

pub(crate) fn handle_vector_command(
    path: &Path,
    _graph: &str,
    graph_file: &GraphFile,
    command: &VectorCommand,
    _cwd: &Path,
) -> Result<String> {
    match command {
        VectorCommand::Import(args) => {
            let vector_path = path
                .parent()
                .map(|p| p.join(".kg.vectors.json"))
                .unwrap_or_else(|| PathBuf::from(".kg.vectors.json"));
            let store =
                vectors::VectorStore::import_jsonl(std::path::Path::new(&args.input), graph_file)?;
            store.save(&vector_path)?;
            Ok(format!(
                "+ imported {} vectors (dim={}) to {}\n",
                store.vectors.len(),
                store.dimension,
                vector_path.display()
            ))
        }
        VectorCommand::Stats(_args) => {
            let vector_path = path
                .parent()
                .map(|p| p.join(".kg.vectors.json"))
                .unwrap_or_else(|| PathBuf::from(".kg.vectors.json"));
            if !vector_path.exists() {
                return Ok(String::from("= vectors\nnot initialized\n"));
            }
            let store = vectors::VectorStore::load(&vector_path)?;
            let node_ids: Vec<_> = store.vectors.keys().cloned().collect();
            let in_graph = node_ids
                .iter()
                .filter(|id| graph_file.node_by_id(id).is_some())
                .count();
            Ok(format!(
                "= vectors\ndimension: {}\ntotal: {}\nin_graph: {}\n",
                store.dimension,
                store.vectors.len(),
                in_graph
            ))
        }
    }
}

#[derive(Debug, Serialize)]
struct BaselineCostMetrics {
    find_operations: usize,
    token_cost_estimate: Option<f64>,
    token_cost_note: &'static str,
}

#[derive(Debug, Serialize)]
struct BaselineQualityScore {
    description_coverage: f64,
    facts_coverage: f64,
    duplicate_penalty: f64,
    edge_gap_penalty: f64,
    score_0_100: f64,
}

#[derive(Debug, Serialize)]
struct BaselineReport {
    graph: String,
    quality: crate::analysis::QualitySnapshot,
    quality_score: BaselineQualityScore,
    cost: BaselineCostMetrics,
    golden: Option<retrieval_eval::GoldenSetReport>,
}

fn parse_find_operations(graph_path: &Path) -> Result<usize> {
    let Some(path) = access_log::first_existing_access_log_path(graph_path) else {
        return Ok(0);
    };

    let content = std::fs::read_to_string(path)?;
    let mut find_ops = 0usize;
    for line in content.lines() {
        let mut parts = line.split('\t');
        let _ts = parts.next();
        if let Some(op) = parts.next()
            && op == "FIND"
        {
            find_ops += 1;
        }
    }
    Ok(find_ops)
}

fn compute_quality_score(snapshot: &crate::analysis::QualitySnapshot) -> BaselineQualityScore {
    let total_nodes = snapshot.total_nodes as f64;
    let description_coverage = if total_nodes > 0.0 {
        (snapshot
            .total_nodes
            .saturating_sub(snapshot.missing_descriptions)) as f64
            / total_nodes
    } else {
        1.0
    };
    let facts_coverage = if total_nodes > 0.0 {
        (snapshot.total_nodes.saturating_sub(snapshot.missing_facts)) as f64 / total_nodes
    } else {
        1.0
    };

    let duplicate_penalty = if snapshot.total_nodes > 1 {
        let max_pairs = (snapshot.total_nodes * (snapshot.total_nodes - 1) / 2) as f64;
        (snapshot.duplicate_pairs as f64 / max_pairs).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let edge_candidates = snapshot.edge_gaps.total_candidates();
    let edge_gap_penalty = if edge_candidates > 0 {
        (snapshot.edge_gaps.total_missing() as f64 / edge_candidates as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let score = 100.0
        * (0.35 * description_coverage
            + 0.35 * facts_coverage
            + 0.15 * (1.0 - duplicate_penalty)
            + 0.15 * (1.0 - edge_gap_penalty));

    BaselineQualityScore {
        description_coverage,
        facts_coverage,
        duplicate_penalty,
        edge_gap_penalty,
        score_0_100: score,
    }
}

fn eval_golden_set(
    graph: &GraphFile,
    args: &BaselineArgs,
) -> Result<Option<retrieval_eval::GoldenSetReport>> {
    if matches!(args.mode, CliFindMode::Vector) {
        anyhow::bail!("baseline does not support --mode vector");
    }

    let Some(path) = args.golden.as_ref() else {
        return Ok(None);
    };

    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read golden set: {path}"))?;
    let fixture = retrieval_eval::GoldenFixture::parse(&raw)?;
    // Fail hard on missing/empty expectations or unknown expected IDs.
    // Legacy bare-array fixtures (no declared graph) keep the historical
    // behaviour of evaluating to zero hits, which the quality gate rejects;
    // fixtures that name their target graph are validated strictly here.
    if fixture.graph.is_some() {
        let graph_ids: std::collections::HashSet<String> =
            graph.nodes.iter().map(|n| n.id.clone()).collect();
        fixture.validate_against_graph(&graph_ids)?;
    }

    let k = args.find_limit;
    if k == 0 {
        anyhow::bail!("--find-limit must be at least 1 for golden evaluation");
    }
    let mode_label = find_mode_label(args.mode);
    if let Some(graph_name) = fixture.graph.as_deref()
        && graph_name != graph.metadata.name
    {
        anyhow::bail!(
            "golden set targets graph `{graph_name}` but the loaded graph is `{}`",
            graph.metadata.name
        );
    }
    if let Some(fixture_mode) = fixture.mode.as_deref()
        && fixture_mode != mode_label
    {
        anyhow::bail!(
            "golden set records mode `{fixture_mode}` but evaluation runs `{mode_label}`"
        );
    }
    if let Some(fixture_k) = fixture.k
        && fixture_k != k
    {
        anyhow::bail!("golden set records k={fixture_k} but --find-limit is {k}");
    }

    let mode = map_find_mode(args.mode);
    let mut case_metrics = Vec::with_capacity(fixture.cases.len());
    let mut duplicate_returns = 0usize;
    for case in &fixture.cases {
        let returned: Vec<String> =
            output::find_nodes(graph, &case.query, k, args.include_features, false, mode)
                .into_iter()
                .map(|node| node.id)
                .collect();
        let metrics = retrieval_eval::evaluate_case(&returned, &case.expected, k)
            .with_context(|| format!("golden case {}", case.id))?;
        duplicate_returns += metrics.duplicate_returns;
        case_metrics.push(metrics);
    }

    let mut false_positives = 0usize;
    for case in &fixture.no_match {
        let hits = output::find_nodes(graph, &case.query, k, args.include_features, false, mode);
        if !hits.is_empty() {
            false_positives += 1;
        }
    }

    Ok(Some(retrieval_eval::aggregate(
        &fixture.fixture_version,
        mode_label,
        k,
        &case_metrics,
        fixture.no_match.len(),
        false_positives,
        duplicate_returns,
    )))
}

fn find_mode_label(mode: CliFindMode) -> &'static str {
    match mode {
        CliFindMode::Fuzzy => "fuzzy",
        CliFindMode::Bm25 => "bm25",
        CliFindMode::Hybrid => "hybrid",
        CliFindMode::Vector => "vector",
    }
}

pub(crate) fn build_baseline_report(
    cwd: &Path,
    graph_name: &str,
    graph: &GraphFile,
    quality: &crate::analysis::QualitySnapshot,
    args: &BaselineArgs,
) -> Result<BaselineReport> {
    let graph_root = default_graph_root(cwd);
    let graph_path = resolve_graph_path(cwd, &graph_root, graph_name)?;
    let find_operations = parse_find_operations(&graph_path)?;

    let cost = BaselineCostMetrics {
        find_operations,
        token_cost_estimate: None,
        token_cost_note: "token cost unavailable in current logs (instrumentation pending)",
    };

    let quality_score = compute_quality_score(quality);
    let golden = eval_golden_set(graph, args)?;

    Ok(BaselineReport {
        graph: graph_name.to_owned(),
        quality: crate::analysis::QualitySnapshot {
            total_nodes: quality.total_nodes,
            missing_descriptions: quality.missing_descriptions,
            missing_facts: quality.missing_facts,
            duplicate_pairs: quality.duplicate_pairs,
            edge_gaps: crate::analysis::EdgeGapSnapshot {
                datastore_candidates: quality.edge_gaps.datastore_candidates,
                datastore_missing_stored_in: quality.edge_gaps.datastore_missing_stored_in,
                process_candidates: quality.edge_gaps.process_candidates,
                process_missing_incoming: quality.edge_gaps.process_missing_incoming,
            },
        },
        quality_score,
        cost,
        golden,
    })
}

pub(crate) fn baseline_value(
    cwd: &Path,
    graph_name: &str,
    graph: &GraphFile,
    quality: &crate::analysis::QualitySnapshot,
    args: &BaselineArgs,
) -> Result<serde_json::Value> {
    let report = build_baseline_report(cwd, graph_name, graph, quality, args)?;
    serde_json::to_value(report).context("failed to serialize baseline report")
}

pub(crate) fn render_baseline_report(
    cwd: &Path,
    graph_name: &str,
    graph: &GraphFile,
    quality: &crate::analysis::QualitySnapshot,
    args: &BaselineArgs,
) -> Result<String> {
    let report = build_baseline_report(cwd, graph_name, graph, quality, args)?;

    if args.json {
        let rendered = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned());
        return Ok(format!("{rendered}\n"));
    }

    let mut lines = vec![String::from("= baseline")];
    lines.push(format!("graph: {}", report.graph));
    lines.push(format!(
        "quality_score_0_100: {:.1}",
        report.quality_score.score_0_100
    ));
    lines.push(String::from("quality:"));
    lines.push(format!("- total_nodes: {}", report.quality.total_nodes));
    lines.push(format!(
        "- missing_descriptions: {} ({:.1}%)",
        report.quality.missing_descriptions,
        report
            .quality_score
            .description_coverage
            .mul_add(-100.0, 100.0)
    ));
    lines.push(format!(
        "- missing_facts: {} ({:.1}%)",
        report.quality.missing_facts,
        report.quality_score.facts_coverage.mul_add(-100.0, 100.0)
    ));
    lines.push(format!(
        "- duplicate_pairs: {}",
        report.quality.duplicate_pairs
    ));
    lines.push(format!(
        "- edge_gaps: {} / {}",
        report.quality.edge_gaps.total_missing(),
        report.quality.edge_gaps.total_candidates()
    ));

    lines.push(String::from("cost:"));
    lines.push(format!(
        "- find_operations: {}",
        report.cost.find_operations
    ));
    lines.push(format!("- token_cost: {}", report.cost.token_cost_note));

    if let Some(golden) = report.golden {
        lines.push(String::from("golden_set:"));
        lines.push(format!("- fixture_version: {}", golden.fixture_version));
        lines.push(format!("- mode: {}", golden.mode));
        lines.push(format!("- k: {}", golden.k));
        lines.push(format!("- evaluated: {}", golden.evaluated));
        lines.push(format!("- cases: {}", golden.cases));
        if golden.evaluated {
            lines.push(format!("- hit_rate: {:.1}%", golden.hit_rate * 100.0));
            lines.push(format!("- top1_rate: {:.1}%", golden.top1_rate * 100.0));
            lines.push(format!("- mrr: {:.3}", golden.mrr));
            lines.push(format!("- ndcg@k: {:.3}", golden.ndcg_at_k));
        } else {
            lines.push(String::from(
                "- note: no positive cases, evaluation skipped",
            ));
        }
        lines.push(format!("- no_match_cases: {}", golden.no_match_cases));
        lines.push(format!("- false_positives: {}", golden.false_positives));
        lines.push(format!(
            "- false_positive_rate: {:.1}%",
            golden.false_positive_rate * 100.0
        ));
        lines.push(format!("- duplicate_returns: {}", golden.duplicate_returns));
    }

    Ok(format!("{}\n", lines.join("\n")))
}

// ---------------------------------------------------------------------------
// Graph lifecycle helpers
// ---------------------------------------------------------------------------

/// Returns the default graph root directory for this environment.
///
/// This is primarily exposed for embedding use-cases (e.g. kg-mcp), so they
/// can resolve graph paths consistently with the CLI.
pub fn default_graph_root(cwd: &Path) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    graph_root_from(home.as_deref(), cwd)
}

fn graph_root_from(home: Option<&Path>, cwd: &Path) -> PathBuf {
    match home {
        Some(home) => home.join(".kg").join("graphs"),
        None => cwd.join(".kg").join("graphs"),
    }
}

/// Resolve a graph identifier/path to an on-disk JSON file.
///
/// This is primarily exposed for embedding use-cases (e.g. kg-mcp), so they
/// can resolve graph paths consistently with the CLI.
pub fn resolve_graph_path(cwd: &Path, graph_root: &Path, graph: &str) -> Result<PathBuf> {
    let store = graph_store(cwd, graph_root, false)?;
    store.resolve_graph_path(graph)
}

/// Discover the selectable graphs for a workspace: every readable graph name
/// paired with the path the readonly resolver selects for it, derived from
/// the one backend-aware inventory shared by CLI list, SCL list graphs and
/// the MCP graph resource. Invalid candidates are skipped, never repaired.
pub fn discovered_graphs(cwd: &Path) -> Result<Vec<(String, PathBuf)>> {
    let store = graph_store(cwd, &default_graph_root(cwd), false)?;
    store.list_graphs()
}

/// Resolve and (if needed) persist `user_short_uid` for sidecar logging.
pub fn sidecar_user_short_uid(cwd: &Path) -> String {
    config::ensure_user_short_uid(cwd)
}

// ---------------------------------------------------------------------------
// Validation renderers (check vs audit differ in header only)
// ---------------------------------------------------------------------------

pub(crate) fn format_validation_report(
    header: &str,
    errors: &[String],
    warnings: &[String],
    errors_only: bool,
    warnings_only: bool,
    limit: usize,
) -> String {
    let mut lines = vec![format!("= {header}")];
    lines.push(format!(
        "status: {}",
        if errors.is_empty() {
            "VALID"
        } else {
            "INVALID"
        }
    ));
    lines.push(format!("errors: {}", errors.len()));
    lines.push(format!("warnings: {}", warnings.len()));
    if !warnings_only {
        lines.push("error-list:".to_owned());
        for error in errors.iter().take(limit) {
            lines.push(format!("- {error}"));
        }
    }
    if !errors_only {
        lines.push("warning-list:".to_owned());
        for warning in warnings.iter().take(limit) {
            lines.push(format!("- {warning}"));
        }
    }
    format!("{}\n", lines.join("\n"))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{ClusterSkill, ClustersArgs};
    use tempfile::tempdir;

    fn fixture_graph() -> GraphFile {
        serde_json::from_str(include_str!("../graph-example-fridge.json")).expect("fixture graph")
    }

    fn exec_safe(args: &[&str], cwd: &Path) -> Result<String> {
        run_args_safe(args.iter().map(OsString::from), cwd)
    }

    #[test]
    fn graph_root_prefers_home_directory() {
        let cwd = Path::new("/tmp/workspace");
        let home = Path::new("/tmp/home");
        assert_eq!(
            graph_root_from(Some(home), cwd),
            PathBuf::from("/tmp/home/.kg/graphs")
        );
        assert_eq!(
            graph_root_from(None, cwd),
            PathBuf::from("/tmp/workspace/.kg/graphs")
        );
    }

    #[test]
    fn get_renders_compact_symbolic_view() {
        let graph = fixture_graph();
        let node = graph.node_by_id("concept:refrigerator").expect("node");
        let rendered = output::render_node(&graph, node, false);
        assert!(rendered.contains("# concept:refrigerator | Lodowka"));
        assert!(rendered.contains("aka: Chlodziarka, Fridge"));
        assert!(rendered.contains("-> HAS | concept:cooling_chamber | Komora Chlodzenia"));
        assert!(rendered.contains("-> HAS | concept:temperature | Temperatura"));
    }

    #[test]
    fn help_lists_mvp_commands() {
        let help = Cli::try_parse_from(["kg", "--help"]).expect_err("help exits");
        let rendered = help.to_string();
        assert!(!rendered.contains("▓ ▄▄"));
        assert!(rendered.contains("create"));
        assert!(rendered.contains("list"));
        assert!(!rendered.contains("feedback-log"));
        assert!(!rendered.contains("feedback-summary"));
        assert!(rendered.contains("fridge node"));
        assert!(rendered.contains("edge"));
        assert!(rendered.contains("quality"));
        assert!(rendered.contains("kg graph fridge stats"));
    }

    #[test]
    fn run_args_safe_returns_error_instead_of_exiting() {
        let dir = tempdir().expect("tempdir");
        let err = exec_safe(&["kg", "create"], dir.path()).expect_err("parse error");
        let rendered = err.to_string();
        assert!(rendered.contains("required arguments were not provided"));
        assert!(rendered.contains("<GRAPH_NAME>"));
    }

    #[test]
    fn colorize_cli_output_styles_key_lines() {
        let rendered = "? weather (1)\nscore: 1000\n# concept:rain | Rain [Concept]\n-> DEPENDS_ON | process:forecast | Forecast\n";
        let colored = colorize_cli_output(rendered);
        assert!(colored.contains("\x1b[1;33m? weather (1)\x1b[0m"));
        assert!(colored.contains("\x1b[1;35mscore: 1000\x1b[0m"));
        assert!(colored.contains("\x1b[1;36m# concept:rain | Rain [Concept]\x1b[0m"));
        assert!(colored.contains("\x1b[34m-> DEPENDS_ON | process:forecast | Forecast\x1b[0m"));
    }

    #[test]
    fn colorize_cli_output_leaves_json_unchanged() {
        let rendered = "{\n  \"nodes\": []\n}\n";
        assert_eq!(colorize_cli_output(rendered), rendered);
    }

    #[test]
    fn colorize_cli_output_preserves_trailing_newline() {
        let rendered = "line one\nline two\n";
        assert!(colorize_cli_output(rendered).ends_with('\n'));
    }

    #[test]
    fn execute_clusters_sorts_by_relevance_then_size() {
        let mut graph = GraphFile::new("score");
        graph.nodes.push(Node {
            id: "@:cluster_0001".to_owned(),
            r#type: "@".to_owned(),
            name: "Cluster 1".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        graph.nodes.push(Node {
            id: "@:cluster_0002".to_owned(),
            r#type: "@".to_owned(),
            name: "Cluster 2".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        for id in ["concept:a", "concept:b", "concept:c", "concept:d"] {
            graph.nodes.push(Node {
                id: id.to_owned(),
                r#type: "Concept".to_owned(),
                name: id.to_owned(),
                properties: NodeProperties::default(),
                source_files: vec![],
            });
        }
        graph.edges.push(Edge {
            source_id: "@:cluster_0001".to_owned(),
            relation: "HAS".to_owned(),
            target_id: "concept:a".to_owned(),
            properties: EdgeProperties {
                detail: "0.95".to_owned(),
                ..Default::default()
            },
        });
        graph.edges.push(Edge {
            source_id: "@:cluster_0001".to_owned(),
            relation: "HAS".to_owned(),
            target_id: "concept:b".to_owned(),
            properties: EdgeProperties {
                detail: "0.85".to_owned(),
                ..Default::default()
            },
        });
        graph.edges.push(Edge {
            source_id: "@:cluster_0002".to_owned(),
            relation: "HAS".to_owned(),
            target_id: "concept:c".to_owned(),
            properties: EdgeProperties {
                detail: "0.70".to_owned(),
                ..Default::default()
            },
        });
        graph.edges.push(Edge {
            source_id: "@:cluster_0002".to_owned(),
            relation: "HAS".to_owned(),
            target_id: "concept:d".to_owned(),
            properties: EdgeProperties {
                detail: "0.65".to_owned(),
                ..Default::default()
            },
        });

        let rendered = render_clusters(
            &graph,
            &ClustersArgs {
                limit: 10,
                json: false,
                skill: None,
            },
        );
        let first = rendered.find("@:cluster_0001").expect("cluster 1 present");
        let second = rendered.find("@:cluster_0002").expect("cluster 2 present");
        assert!(first < second);
    }

    #[test]
    fn execute_clusters_gardener_mode_emits_actions() {
        let mut graph = GraphFile::new("score");
        graph.nodes.push(Node {
            id: "@:cluster_0001".to_owned(),
            r#type: "@".to_owned(),
            name: "Cluster 1".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        graph.nodes.push(Node {
            id: "concept:a".to_owned(),
            r#type: "Concept".to_owned(),
            name: "A".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec![],
        });
        graph.edges.push(Edge {
            source_id: "@:cluster_0001".to_owned(),
            relation: "HAS".to_owned(),
            target_id: "concept:a".to_owned(),
            properties: EdgeProperties {
                detail: "0.9".to_owned(),
                ..Default::default()
            },
        });

        let rendered = render_clusters(
            &graph,
            &ClustersArgs {
                limit: 5,
                json: false,
                skill: Some(ClusterSkill::Gardener),
            },
        );
        assert!(rendered.contains("= gardener clusters"));
        assert!(rendered.contains("action: review cluster"));
    }

    #[test]
    fn find_latest_score_snapshot_picks_newest_timestamp() {
        let dir = tempdir().expect("tempdir");
        let graph_path = dir.path().join("fridge.kg");
        std::fs::write(&graph_path, "").expect("graph file");
        let cache_dir = crate::cache_paths::cache_root_for_graph(&graph_path);
        std::fs::create_dir_all(&cache_dir).expect("cache dir");
        let older = cache_dir.join("fridge.score.100.kg");
        let newer = cache_dir.join("fridge.score.200.kg");
        std::fs::write(&older, "").expect("older");
        std::fs::write(&newer, "").expect("newer");

        let latest = find_latest_score_snapshot(&graph_path)
            .expect("latest")
            .expect("some path");
        assert_eq!(latest, newer);
    }

    #[test]
    fn baseline_rejects_vector_mode() {
        let graph = fixture_graph();
        let err = eval_golden_set(
            &graph,
            &BaselineArgs {
                find_limit: 5,
                include_features: true,
                mode: CliFindMode::Vector,
                golden: None,
                json: false,
            },
        )
        .expect_err("vector mode should be rejected for baseline");
        assert!(
            err.to_string()
                .contains("baseline does not support --mode vector")
        );
    }
}
