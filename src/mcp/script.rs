//! MCP script orchestration.
//!
//! Parsing stays in `scl` / the shared clap command model; every command runs
//! through `crate::run_typed`, so MCP has no business logic of its own.

use std::ffi::OsString;
use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use serde_json::{Value, json};

use crate::app::contract::{AppError, CommitOutcome, ErrorCategory, ResultData};
use crate::mcp::help::{get_help, scl_cheat_sheet};
use crate::mcp::scope::{
    CanonicalScope, classify_canonical_scope, graph_required_message, normalize_canonical_args,
    redact_cli_args, scl_requires_graph,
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
}

impl StepError {
    fn from_app(error: &AppError) -> Self {
        Self {
            code: error.category.as_str().to_owned(),
            message: error.message.clone(),
        }
    }

    fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            code: category.as_str().to_owned(),
            message: message.into(),
        }
    }
}

pub fn run_script(cwd: &Path, request: ScriptRequest) -> Result<ScriptOutcome, ScriptRequestError> {
    let mut selected_graph = request
        .graph
        .as_deref()
        .map(str::trim)
        .filter(|graph| !graph.is_empty())
        .map(str::to_owned);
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
                        let mut graphs = discover_graph_names(cwd);
                        graphs.sort();
                        let help_text = if graphs.is_empty() {
                            "No graphs found.".to_owned()
                        } else {
                            format!("Available graphs:\n  {}", graphs.join("\n  "))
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
            Err(error) if error.category == crate::scl::category::UNKNOWN_VERB => {}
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
                let step_error = StepError::new(
                    scl_error_category(&error.category),
                    format!("{}: {}", error.message, error.expected_grammar),
                );
                text.push_str(&format!("> {trimmed}\nSCL ERROR: {}\n", error.message));
                steps.push(ScriptStep {
                    index: steps.len(),
                    command: trimmed.to_owned(),
                    cmd: trimmed.to_owned(),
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
                    Some(StepError::new(
                        ErrorCategory::DurabilityUncertain,
                        uncertainty_message(commit.as_ref()),
                    ))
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
                kind: StepKind::Kg,
                status: StepStatus::Error,
                ok: false,
                graph: None,
                data: None,
                error: Some(StepError::from_app(&error)),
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
                kind: StepKind::Kg,
                status: StepStatus::Error,
                ok: false,
                graph: None,
                data: None,
                error: Some(StepError::new(ErrorCategory::Internal, message)),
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
        kind: StepKind::Validation,
        status: StepStatus::Error,
        ok: false,
        graph: None,
        data: None,
        error: Some(StepError::new(ErrorCategory::GraphRequired, message)),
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
        kind: StepKind::Kg,
        status: StepStatus::Error,
        ok: false,
        graph: None,
        data: None,
        error: Some(StepError::new(ErrorCategory::InvalidArgument, error)),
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

fn scl_error_category(category: &str) -> ErrorCategory {
    match category {
        crate::scl::category::UNKNOWN_VERB => ErrorCategory::InvalidArgument,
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

fn discover_graph_names(cwd: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(crate::default_graph_root(cwd)) {
        for entry in entries.flatten() {
            if let Some(name) = entry.path().file_stem().and_then(|value| value.to_str()) {
                names.push(name.to_owned());
            }
        }
    }
    names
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
    fn mode_names_are_stable() {
        assert_eq!(mode_name(ScriptMode::BestEffort), "best_effort");
        assert_eq!(mode_name(ScriptMode::Strict), "strict");
    }
}
