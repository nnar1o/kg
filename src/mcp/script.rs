//! MCP script orchestration.
//!
//! Parsing stays in `scl` / the shared clap command model; every command runs
//! through `crate::run_typed`, so MCP has no business logic of its own.

use std::ffi::OsString;
use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use serde_json::{Value, json};

use crate::app::contract::{
    AppError, CommitOutcome, ErrorCategory, ErrorReason, Recovery, RecoveryAction, ResultData,
};
use crate::mcp::help::{get_help, scl_cheat_sheet};
use crate::mcp::scope::{
    CanonicalScope, classify_canonical_scope, graph_required_message, initial_graph,
    normalize_canonical_args, redact_cli_args, scl_requires_graph, unsupported_graph_form_example,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptMode {
    BestEffort,
    Strict,
}

impl ScriptMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BestEffort => "best_effort",
            Self::Strict => "strict",
        }
    }

    pub fn parse(raw: Option<&str>) -> Result<Self, ScriptRequestError> {
        match raw.unwrap_or("best_effort") {
            "best_effort" => Ok(Self::BestEffort),
            "strict" => Ok(Self::Strict),
            other => Err(ScriptRequestError {
                message: format!("invalid mode: expected best_effort or strict, got {other}"),
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScriptRequest {
    pub script: String,
    pub graph: Option<String>,
    pub mode: ScriptMode,
    pub debug: bool,
}

#[derive(Debug, Clone)]
pub struct ScriptRequestError {
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScriptOutcome {
    pub text: String,
    pub steps: Vec<ScriptStep>,
    pub has_errors: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScriptStep {
    pub index: usize,
    pub command: String,
    /// Compatibility field for clients that read the former step shape.
    pub cmd: String,
    /// Normalized command identifier used for transport-only classification;
    /// never serialized, so legacy step shapes stay identical.
    #[serde(skip)]
    pub command_id: Option<String>,
    pub kind: StepKind,
    pub status: StepStatus,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<ResultData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<StepError>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<crate::app::contract::Warning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stdout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scl_error: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debug: Option<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Ok,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Kg,
    SclDirective,
    SclHelp,
    SclListTypes,
    SclListRelations,
    SclListGraphs,
    SclListNodes,
    SclListEdges,
    Validation,
    Scl,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<ErrorReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<Recovery>,
}

impl StepError {
    pub(crate) fn from_app(error: &AppError) -> Self {
        let mut step = Self {
            code: error.category.as_str().to_owned(),
            message: error.message.clone(),
            reason: error.reason,
            recovery: error.recovery.as_deref().cloned(),
        };
        // Category-level defaults only fill gaps the originating boundary
        // left unspecified; typed reason/recovery already present win.
        if step.recovery.is_none() {
            let recovery = match error.category {
                ErrorCategory::Validation => {
                    if step.reason.is_none() {
                        step.reason = Some(ErrorReason::InvalidValue);
                    }
                    Some(Recovery::new(RecoveryAction::CorrectArguments))
                }
                ErrorCategory::Conflict => Some(Recovery::new(RecoveryAction::CheckExistingNode)),
                ErrorCategory::Io => Some(Recovery::new(RecoveryAction::ContinueWithoutKg)),
                ErrorCategory::Internal => Some(Recovery::new(RecoveryAction::InspectFailure)),
                _ => None,
            };
            step.recovery = recovery;
        }
        step
    }

    pub(crate) fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            code: category.as_str().to_owned(),
            message: message.into(),
            reason: None,
            recovery: None,
        }
    }

    pub(crate) fn with_reason_recovery(mut self, reason: ErrorReason, recovery: Recovery) -> Self {
        self.reason = Some(reason);
        self.recovery = Some(recovery.sanitized());
        self
    }

    fn with_recovery(mut self, recovery: Recovery) -> Self {
        self.recovery = Some(recovery.sanitized());
        self
    }

    /// Attach bounded existing-graph hints to a missing-graph error without
    /// choosing a graph for the caller.
    pub(crate) fn with_graph_hints(mut self, cwd: &Path) -> Self {
        if self.reason == Some(ErrorReason::GraphNotFound) {
            let recovery = self
                .recovery
                .unwrap_or_else(|| Recovery::new(RecoveryAction::SelectGraph));
            self.recovery = Some(graph_hint_recovery(recovery, cwd));
        }
        self
    }
}

pub fn run_script(cwd: &Path, request: ScriptRequest) -> Result<ScriptOutcome, ScriptRequestError> {
    run_script_with_default(cwd, request, None)
}

/// Run a script with an immutable instance default graph (resolved once at
/// server startup). The default only supplies the initial scope for requests
/// that do not pass `graph`; `use` directives and explicit canonical prefixes
/// still override it per script/line, and it never changes between requests.
pub fn run_script_with_default(
    cwd: &Path,
    request: ScriptRequest,
    instance_default_graph: Option<String>,
) -> Result<ScriptOutcome, ScriptRequestError> {
    let mut selected_graph =
        initial_graph(request.graph.as_deref(), instance_default_graph.as_deref()).map_err(
            |_| ScriptRequestError {
                message: "invalid_argument: graph must not be blank when supplied".to_owned(),
            },
        )?;
    let mut scl_ctx = crate::scl::Ctx::new(selected_graph.clone().unwrap_or_default(), false);
    let mut text = String::new();
    let mut steps: Vec<ScriptStep> = Vec::new();

    for raw in crate::scl::split_script(&request.script) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if trimmed == "strict" {
            scl_ctx.strict = true;
            text.push_str("> strict mode enabled for subsequent lines\n");
            steps.push(directive_step(
                steps.len(),
                trimmed,
                StepKind::SclDirective,
                selected_graph.clone(),
                request.debug,
                None,
            ));
            continue;
        }
        if let Some(graph_name) = trimmed.strip_prefix("use ") {
            let candidate = graph_name.trim();
            if !candidate.is_empty() && !candidate.contains(char::is_whitespace) {
                scl_ctx.graph = candidate.to_owned();
                selected_graph = Some(candidate.to_owned());
                text.push_str(&format!("> using graph: {candidate}\n"));
                steps.push(directive_step(
                    steps.len(),
                    trimmed,
                    StepKind::SclDirective,
                    selected_graph.clone(),
                    request.debug,
                    None,
                ));
                continue;
            }
        }

        let mut scl_handled = false;
        match crate::scl::parse_line(trimmed, &scl_ctx) {
            Ok(Some(canonical)) => {
                if scl_requires_graph(&canonical) && selected_graph.is_none() {
                    push_graph_required(
                        cwd,
                        trimmed,
                        request.mode,
                        &mut text,
                        &mut steps,
                        request.debug,
                    );
                    if request.mode == ScriptMode::Strict {
                        break;
                    }
                    continue;
                }
                match &canonical {
                    crate::scl::CanonicalLine::Help { topic } => {
                        let help_text = match topic {
                            Some(topic) if topic == "scl" => scl_cheat_sheet(),
                            Some(topic) => format!("{}\n\n{}", scl_cheat_sheet(), get_help(topic)),
                            None => format!("{}\n\n{}", scl_cheat_sheet(), get_help("all")),
                        };
                        text.push_str(&help_text);
                        steps.push(text_step(
                            steps.len(),
                            trimmed,
                            StepKind::SclHelp,
                            selected_graph.clone(),
                            help_text,
                            request.debug,
                        ));
                        scl_handled = true;
                    }
                    crate::scl::CanonicalLine::ListTypes => {
                        let prefixes: Vec<String> = crate::TYPE_TO_PREFIX
                            .iter()
                            .map(|(node_type, prefix)| format!("  {node_type} → {prefix}"))
                            .collect();
                        let help_text = format!(
                            "Valid node types:\n  {}\n\nType-to-prefix mapping:\n{}",
                            crate::VALID_TYPES.join(", "),
                            prefixes.join("\n"),
                        );
                        text.push_str(&help_text);
                        steps.push(text_step(
                            steps.len(),
                            trimmed,
                            StepKind::SclListTypes,
                            selected_graph.clone(),
                            help_text,
                            request.debug,
                        ));
                        scl_handled = true;
                    }
                    crate::scl::CanonicalLine::ListRelations => {
                        let rules: Vec<String> = crate::EDGE_TYPE_RULES
                            .iter()
                            .map(|(relation, sources, targets)| {
                                let sources = if sources.is_empty() {
                                    "any".to_owned()
                                } else {
                                    sources.join(", ")
                                };
                                let targets = if targets.is_empty() {
                                    "any".to_owned()
                                } else {
                                    targets.join(", ")
                                };
                                format!("  {relation}: {sources} → {targets}")
                            })
                            .collect();
                        let help_text = format!(
                            "Valid relations:\n  {}\n\nEdge type rules:\n{}",
                            crate::VALID_RELATIONS.join(", "),
                            rules.join("\n"),
                        );
                        text.push_str(&help_text);
                        steps.push(text_step(
                            steps.len(),
                            trimmed,
                            StepKind::SclListRelations,
                            selected_graph.clone(),
                            help_text,
                            request.debug,
                        ));
                        scl_handled = true;
                    }
                    crate::scl::CanonicalLine::ListGraphs => {
                        match crate::discovered_graphs(cwd) {
                            Ok(graphs) => {
                                let names: Vec<String> =
                                    graphs.into_iter().map(|(name, _)| name).collect();
                                let help_text = if names.is_empty() {
                                    "No graphs found.".to_owned()
                                } else {
                                    format!("Available graphs:\n  {}", names.join("\n  "))
                                };
                                text.push_str(&help_text);
                                steps.push(text_step(
                                    steps.len(),
                                    trimmed,
                                    StepKind::SclListGraphs,
                                    selected_graph.clone(),
                                    help_text,
                                    request.debug,
                                ));
                            }
                            Err(error) => {
                                let message = format!("graph discovery unavailable: {error:#}");
                                text.push_str(&format!("> {trimmed}\nERROR: {message}\n"));
                                steps.push(ScriptStep {
                                    index: steps.len(),
                                    command: trimmed.to_owned(),
                                    cmd: trimmed.to_owned(),
                                    command_id: None,
                                    kind: StepKind::SclListGraphs,
                                    status: StepStatus::Error,
                                    ok: false,
                                    graph: selected_graph.clone(),
                                    data: None,
                                    error: Some(
                                        StepError::new(ErrorCategory::Io, message).with_recovery(
                                            Recovery::new(RecoveryAction::ContinueWithoutKg),
                                        ),
                                    ),
                                    warnings: Vec::new(),
                                    commit: None,
                                    stdout: None,
                                    scl_error: None,
                                    debug: request
                                        .debug
                                        .then(|| json!({ "mode": mode_name(request.mode) })),
                                });
                            }
                        }
                        scl_handled = true;
                    }
                    crate::scl::CanonicalLine::ListNodes => {
                        let help_text = "Use `find . --limit N` to search nodes, or `stats` for node type counts.\n\
                                        For a full list, use KQL: `MATCH (n) RETURN n`.";
                        text.push_str(help_text);
                        steps.push(text_step(
                            steps.len(),
                            trimmed,
                            StepKind::SclListNodes,
                            selected_graph.clone(),
                            help_text.to_owned(),
                            request.debug,
                        ));
                        scl_handled = true;
                    }
                    crate::scl::CanonicalLine::ListEdges => {
                        let help_text = "Use `stats` or KQL queries to explore edges.\n\
                                        For a full list, use KQL: `MATCH (n)-[r]->(m) RETURN r`.";
                        text.push_str(help_text);
                        steps.push(text_step(
                            steps.len(),
                            trimmed,
                            StepKind::SclListEdges,
                            selected_graph.clone(),
                            help_text.to_owned(),
                            request.debug,
                        ));
                        scl_handled = true;
                    }
                    _ => {}
                }
                if !scl_handled {
                    let args = canonical.to_args(&scl_ctx);
                    scl_handled = true;
                    let result = execute_step(
                        cwd,
                        args,
                        trimmed,
                        request.mode,
                        request.debug,
                        &mut text,
                        &mut steps,
                    );
                    if result.uncertainty || (!result.ok && request.mode == ScriptMode::Strict) {
                        break;
                    }
                }
            }
            Ok(None) => {}
            // Any Err from a recognized SCL verb is a real syntax/validation
            // error: never fall through to canonical parsing (which would
            // misread arguments as graph names). Only Ok(None) — an
            // unrecognized first token — signals canonical fallback.
            Err(error) => {
                let error_json = json!({
                    "ok": false,
                    "error": error.category,
                    "message": error.message,
                    "input": error.input,
                    "expected_grammar": error.expected_grammar,
                    "fix_example": error.fix_example,
                    "canonical_equivalent": error.canonical_equivalent,
                });
                let mut step_error = StepError::new(
                    scl_error_category(&error.category),
                    format!("{}: {}", error.message, error.expected_grammar),
                );
                if let Some(reason) = scl_error_reason(&error.category) {
                    let recovery = scl_error_recovery(reason, cwd);
                    step_error = step_error.with_reason_recovery(reason, recovery);
                }
                text.push_str(&format!("> {trimmed}\nSCL ERROR: {}\n", error.message));
                steps.push(ScriptStep {
                    index: steps.len(),
                    command: trimmed.to_owned(),
                    cmd: trimmed.to_owned(),
                    command_id: None,
                    kind: StepKind::Scl,
                    status: StepStatus::Error,
                    ok: false,
                    graph: selected_graph.clone(),
                    data: Some(ResultData::Text(crate::app::contract::TextResult {
                        text: error_json.to_string(),
                    })),
                    error: Some(step_error),
                    warnings: Vec::new(),
                    commit: None,
                    stdout: None,
                    scl_error: Some(error_json),
                    debug: None,
                });
                if request.mode == ScriptMode::Strict {
                    break;
                }
                continue;
            }
        }
        if scl_handled {
            continue;
        }

        if let Some(example) = unsupported_graph_form_example(trimmed) {
            push_unsupported_graph_form(
                trimmed,
                example,
                request.mode,
                &mut text,
                &mut steps,
                request.debug,
            );
            if request.mode == ScriptMode::Strict {
                break;
            }
            continue;
        }

        let tokens = match crate::scl::tokenize_command(trimmed) {
            Ok(tokens) => tokens,
            Err(error) => {
                push_invalid_argument(
                    trimmed,
                    &error,
                    request.mode,
                    &mut text,
                    &mut steps,
                    request.debug,
                );
                if request.mode == ScriptMode::Strict {
                    break;
                }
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
                        let mut scoped = Vec::with_capacity(args.len() + 1);
                        scoped.push(graph.clone());
                        scoped.extend(args);
                        args = scoped;
                    }
                }
                None => {
                    push_graph_required(
                        cwd,
                        trimmed,
                        request.mode,
                        &mut text,
                        &mut steps,
                        request.debug,
                    );
                    if request.mode == ScriptMode::Strict {
                        break;
                    }
                    continue;
                }
            }
        }

        let mut execution_args: Vec<String> = global_options;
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
        execution_args.extend(args);

        let result = execute_step(
            cwd,
            execution_args
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>(),
            trimmed,
            request.mode,
            request.debug,
            &mut text,
            &mut steps,
        );
        if result.uncertainty || (!result.ok && request.mode == ScriptMode::Strict) {
            break;
        }
    }

    let has_errors = steps.iter().any(|step| !step.ok);
    Ok(ScriptOutcome {
        text,
        steps,
        has_errors,
    })
}

#[derive(Debug, Clone, Copy, Default)]
struct StepResult {
    ok: bool,
    /// A mutation reached primary commit but its durability is unconfirmed;
    /// both script modes must stop to avoid compounding unknown durability.
    uncertainty: bool,
}

fn execute_step(
    cwd: &Path,
    args: Vec<OsString>,
    command: &str,
    _mode: ScriptMode,
    debug: bool,
    text: &mut String,
    steps: &mut Vec<ScriptStep>,
) -> StepResult {
    let started = Instant::now();
    let raw_args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().to_string())
        .collect();
    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push(OsString::from("kg"));
    argv.extend(args);
    let is_mutation = crate::command_is_mutation(&argv);

    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::run_typed(argv, cwd)));

    match outcome {
        Ok(Ok(outcome)) => {
            let stdout = outcome.rendered;
            let commit = outcome.result.commit.clone();
            let uncertainty = commit
                .as_ref()
                .map(|commit| commit.status.is_durability_uncertain())
                .unwrap_or(false);
            let not_committed = commit
                .as_ref()
                .map(|status| status.status.is_not_committed())
                .unwrap_or(false);
            let ok = !uncertainty && !not_committed;
            text.push_str(&format!("> {command}\n{stdout}"));
            steps.push(ScriptStep {
                index: steps.len(),
                command: command.to_owned(),
                cmd: command.to_owned(),
                command_id: Some(outcome.result.command.as_str().to_owned()),
                kind: StepKind::Kg,
                status: if ok {
                    StepStatus::Ok
                } else {
                    StepStatus::Error
                },
                ok,
                graph: outcome.result.scope.graph.clone(),
                data: Some(outcome.result.data.clone()),
                error: if uncertainty {
                    Some(
                        StepError::new(
                            ErrorCategory::DurabilityUncertain,
                            uncertainty_message(commit.as_ref()),
                        )
                        .with_reason_recovery(
                            ErrorReason::DurabilityUncertain,
                            Recovery::new(RecoveryAction::InspectCommit),
                        ),
                    )
                } else {
                    None
                },
                warnings: outcome.result.warnings.clone(),
                commit,
                stdout: Some(stdout),
                scl_error: None,
                debug: debug.then(|| {
                    json!({
                        "args": redact_cli_args(&raw_args),
                        "duration_ms": started.elapsed().as_millis(),
                    })
                }),
            });
            StepResult { ok, uncertainty }
        }
        Ok(Err(error)) => {
            text.push_str(&format!("> {command}\nERROR: {}\n", error.message));
            // A definite pre-commit failure is `not_committed`: nothing reached
            // storage. Record the status so clients never mistake it for a
            // partial commit.
            let commit = is_mutation.then(|| {
                crate::app::contract::CommitOutcome::with_status(
                    crate::app::contract::CommitStatus::NotCommitted,
                    Vec::new(),
                )
            });
            steps.push(ScriptStep {
                index: steps.len(),
                command: command.to_owned(),
                cmd: command.to_owned(),
                command_id: None,
                kind: StepKind::Kg,
                status: StepStatus::Error,
                ok: false,
                graph: None,
                data: None,
                error: Some(StepError::from_app(&error).with_graph_hints(cwd)),
                warnings: Vec::new(),
                commit,
                stdout: None,
                scl_error: None,
                debug: debug.then(|| {
                    json!({
                        "args": redact_cli_args(&raw_args),
                        "duration_ms": started.elapsed().as_millis(),
                    })
                }),
            });
            StepResult {
                ok: false,
                uncertainty: false,
            }
        }
        Err(payload) => {
            let message = panic_payload_to_string(payload);
            text.push_str(&format!(
                "> {command}\nERROR: kg command panicked: {message}\n"
            ));
            steps.push(ScriptStep {
                index: steps.len(),
                command: command.to_owned(),
                cmd: command.to_owned(),
                command_id: None,
                kind: StepKind::Kg,
                status: StepStatus::Error,
                ok: false,
                graph: None,
                data: None,
                error: Some(
                    StepError::new(ErrorCategory::Internal, message)
                        .with_recovery(Recovery::new(RecoveryAction::InspectFailure)),
                ),
                warnings: Vec::new(),
                commit: None,
                stdout: None,
                scl_error: None,
                debug: None,
            });
            StepResult {
                ok: false,
                uncertainty: false,
            }
        }
    }
}

fn uncertainty_message(commit: Option<&CommitOutcome>) -> String {
    match commit.and_then(|commit| commit.warnings.first()) {
        Some(warning) => warning.message.clone(),
        None => "mutation reached primary commit but durability is unconfirmed".to_owned(),
    }
}

fn directive_step(
    index: usize,
    command: &str,
    kind: StepKind,
    graph: Option<String>,
    debug: bool,
    error: Option<StepError>,
) -> ScriptStep {
    ScriptStep {
        index,
        command: command.to_owned(),
        cmd: command.to_owned(),
        command_id: None,
        kind,
        status: if error.is_some() {
            StepStatus::Error
        } else {
            StepStatus::Ok
        },
        ok: error.is_none(),
        graph,
        data: None,
        error,
        warnings: Vec::new(),
        commit: None,
        stdout: None,
        scl_error: None,
        debug: debug.then(|| json!({ "directive": command })),
    }
}

fn text_step(
    index: usize,
    command: &str,
    kind: StepKind,
    graph: Option<String>,
    text: String,
    debug: bool,
) -> ScriptStep {
    ScriptStep {
        index,
        command: command.to_owned(),
        cmd: command.to_owned(),
        command_id: None,
        kind,
        status: StepStatus::Ok,
        ok: true,
        graph,
        data: Some(ResultData::Text(crate::app::contract::TextResult { text })),
        error: None,
        warnings: Vec::new(),
        commit: None,
        stdout: None,
        scl_error: None,
        debug: debug.then(|| json!({ "directive": command })),
    }
}

fn push_graph_required(
    cwd: &Path,
    command: &str,
    mode: ScriptMode,
    text: &mut String,
    steps: &mut Vec<ScriptStep>,
    debug: bool,
) {
    let message = graph_required_message();
    text.push_str(&format!("> {command}\nERROR: {message}\n"));
    steps.push(ScriptStep {
        index: steps.len(),
        command: command.to_owned(),
        cmd: command.to_owned(),
        command_id: None,
        kind: StepKind::Validation,
        status: StepStatus::Error,
        ok: false,
        graph: None,
        data: None,
        error: Some(
            StepError::new(ErrorCategory::GraphRequired, message).with_reason_recovery(
                ErrorReason::GraphRequired,
                graph_hint_recovery(Recovery::new(RecoveryAction::SelectGraph), cwd),
            ),
        ),
        warnings: Vec::new(),
        commit: None,
        stdout: None,
        scl_error: None,
        debug: debug.then(|| json!({ "mode": mode_name(mode) })),
    });
}

fn push_invalid_argument(
    command: &str,
    error: &str,
    mode: ScriptMode,
    text: &mut String,
    steps: &mut Vec<ScriptStep>,
    debug: bool,
) {
    text.push_str(&format!("> {command}\nERROR: {error}\n"));
    steps.push(ScriptStep {
        index: steps.len(),
        command: command.to_owned(),
        cmd: command.to_owned(),
        command_id: None,
        kind: StepKind::Kg,
        status: StepStatus::Error,
        ok: false,
        graph: None,
        data: None,
        error: Some(
            StepError::new(ErrorCategory::InvalidArgument, error).with_reason_recovery(
                ErrorReason::InvalidSyntax,
                Recovery::new(RecoveryAction::CorrectArguments),
            ),
        ),
        warnings: Vec::new(),
        commit: None,
        stdout: None,
        scl_error: None,
        debug: debug.then(|| json!({ "mode": mode_name(mode) })),
    });
}

fn push_unsupported_graph_form(
    command: &str,
    example: Value,
    mode: ScriptMode,
    text: &mut String,
    steps: &mut Vec<ScriptStep>,
    debug: bool,
) {
    let message = "unsupported graph form: use `use <graph>` inside the script or pass the \
                   top-level `graph` argument with canonical `kg <graph> ...` syntax"
        .to_owned();
    text.push_str(&format!("> {command}\nERROR: {message}\n"));
    steps.push(ScriptStep {
        index: steps.len(),
        command: command.to_owned(),
        cmd: command.to_owned(),
        command_id: None,
        kind: StepKind::Kg,
        status: StepStatus::Error,
        ok: false,
        graph: None,
        data: None,
        error: Some(
            StepError::new(ErrorCategory::InvalidArgument, message).with_reason_recovery(
                ErrorReason::UnsupportedCommand,
                Recovery::new(RecoveryAction::CorrectArguments).with_example(example),
            ),
        ),
        warnings: Vec::new(),
        commit: None,
        stdout: None,
        scl_error: None,
        debug: debug.then(|| json!({ "mode": mode_name(mode) })),
    });
}

fn mode_name(mode: ScriptMode) -> &'static str {
    match mode {
        ScriptMode::BestEffort => "best_effort",
        ScriptMode::Strict => "strict",
    }
}

fn scl_error_reason(category: &str) -> Option<ErrorReason> {
    match category {
        crate::scl::category::INVALID_SYNTAX
        | crate::scl::category::UNKNOWN_VERB
        | crate::scl::category::AMBIGUOUS => Some(ErrorReason::InvalidSyntax),
        crate::scl::category::MISSING_REQUIRED_FIELD => Some(ErrorReason::MissingField),
        crate::scl::category::BAD_VALUE_RANGE
        | crate::scl::category::BAD_ID_FORMAT
        | crate::scl::category::UNKNOWN_TYPE
        | crate::scl::category::UNKNOWN_RELATION
        | crate::scl::category::EDGE_TYPE_MISMATCH => Some(ErrorReason::InvalidValue),
        crate::scl::category::GRAPH_NOT_FOUND => Some(ErrorReason::GraphNotFound),
        crate::scl::category::NODE_NOT_FOUND => Some(ErrorReason::NodeNotFound),
        _ => None,
    }
}

fn scl_error_recovery(reason: ErrorReason, cwd: &Path) -> Recovery {
    match reason {
        ErrorReason::GraphNotFound => {
            graph_hint_recovery(Recovery::new(RecoveryAction::SelectGraph), cwd)
        }
        ErrorReason::NodeNotFound => Recovery::new(RecoveryAction::CheckExistingNode),
        _ => Recovery::new(RecoveryAction::CorrectArguments),
    }
}

fn scl_error_category(category: &str) -> ErrorCategory {
    match category {
        crate::scl::category::INVALID_SYNTAX | crate::scl::category::UNKNOWN_VERB => {
            ErrorCategory::InvalidArgument
        }
        crate::scl::category::UNKNOWN_RELATION
        | crate::scl::category::EDGE_TYPE_MISMATCH
        | crate::scl::category::BAD_ID_FORMAT
        | crate::scl::category::UNKNOWN_TYPE
        | crate::scl::category::MISSING_REQUIRED_FIELD
        | crate::scl::category::BAD_VALUE_RANGE => ErrorCategory::Validation,
        crate::scl::category::GRAPH_NOT_FOUND => ErrorCategory::NotFound,
        crate::scl::category::NODE_NOT_FOUND => ErrorCategory::NotFound,
        crate::scl::category::AMBIGUOUS => ErrorCategory::InvalidArgument,
        _ => ErrorCategory::Internal,
    }
}

pub(crate) fn discover_graph_names(cwd: &Path) -> Vec<String> {
    crate::discovered_graphs(cwd)
        .map(|graphs| graphs.into_iter().map(|(name, _)| name).collect())
        .unwrap_or_default()
}

/// Attach the shared read-only inventory as bounded hints to a
/// missing-graph recovery. Discovery failures keep the graph_required /
/// not_found error intact and only mark the hints unavailable.
pub(crate) fn graph_hint_recovery(recovery: Recovery, cwd: &Path) -> Recovery {
    match crate::discovered_graphs(cwd) {
        Ok(graphs) => recovery.with_graphs(graphs.into_iter().map(|(name, _)| name).collect()),
        Err(_) => recovery.with_discovery_unavailable(),
    }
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

/// UTF-8-safe truncation used for optional diagnostic text.
pub fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    let truncated: String = value.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{truncated}...")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_chars_never_splits_a_character() {
        let value = "задача: ошибка проверки";
        let truncated = truncate_chars(value, 10);
        assert!(truncated.chars().count() <= 10);
        assert!(truncated.is_char_boundary(truncated.len()));
        assert!(truncated.ends_with("..."));
    }

    #[test]
    fn invalid_mode_is_a_request_error() {
        let error = ScriptMode::parse(Some("fast")).expect_err("invalid mode");
        assert!(error.message.contains("best_effort"));
    }

    #[test]
    fn scl_categories_map_to_typed_reasons() {
        assert_eq!(
            scl_error_reason(crate::scl::category::INVALID_SYNTAX),
            Some(ErrorReason::InvalidSyntax)
        );
        assert_eq!(
            scl_error_reason(crate::scl::category::MISSING_REQUIRED_FIELD),
            Some(ErrorReason::MissingField)
        );
        assert_eq!(
            scl_error_reason(crate::scl::category::BAD_VALUE_RANGE),
            Some(ErrorReason::InvalidValue)
        );
        assert_eq!(
            scl_error_reason(crate::scl::category::GRAPH_NOT_FOUND),
            Some(ErrorReason::GraphNotFound)
        );
        assert_eq!(
            scl_error_category(crate::scl::category::INVALID_SYNTAX),
            ErrorCategory::InvalidArgument
        );
    }

    #[test]
    fn durability_uncertainty_step_error_requires_commit_inspection() {
        let app = AppError::durability_uncertain("commit unconfirmed");
        let value = serde_json::to_value(StepError::from_app(&app)).expect("serialize");
        assert_eq!(value["code"], "durability_uncertain");
        assert_eq!(value["reason"], "durability_uncertain");
        assert_eq!(value["recovery"]["action"], "inspect_commit");
        assert!(value["recovery"]["example"].is_null());
    }

    #[test]
    fn duplicate_id_step_error_requires_existing_node_check() {
        let app = AppError::duplicate_id("node already exists: concept:fridge");
        let value = serde_json::to_value(StepError::from_app(&app)).expect("serialize");
        assert_eq!(value["code"], "conflict");
        assert_eq!(value["reason"], "duplicate_id");
        assert_eq!(value["recovery"]["action"], "check_existing_node");
        assert!(value["recovery"]["example"].is_null());
    }

    #[test]
    fn io_failure_suggests_continuing_without_kg() {
        let app = AppError::io("permission denied");
        let value = serde_json::to_value(StepError::from_app(&app)).expect("serialize");
        assert_eq!(value["code"], "io");
        assert_eq!(value["recovery"]["action"], "continue_without_kg");
        assert!(value["reason"].is_null());
    }

    #[test]
    fn mode_names_are_stable() {
        assert_eq!(mode_name(ScriptMode::BestEffort), "best_effort");
        assert_eq!(mode_name(ScriptMode::Strict), "strict");
    }
}
