//! Canonical CLI scope normalization shared by the MCP script runner.
//!
//! The canonical fallback uses the same clap grammar as the CLI; this module
//! only separates root options, graph-wrapper options and the graph fragment so
//! MCP scope precedence is explicit and testable.

pub(crate) fn scl_requires_graph(line: &crate::scl::CanonicalLine) -> bool {
    match line {
        crate::scl::CanonicalLine::NodeFind { .. }
        | crate::scl::CanonicalLine::NodeGet { .. }
        | crate::scl::CanonicalLine::NodeAdd { .. }
        | crate::scl::CanonicalLine::NodeModify { .. }
        | crate::scl::CanonicalLine::NodeRemove { .. }
        | crate::scl::CanonicalLine::EdgeAdd { .. }
        | crate::scl::CanonicalLine::EdgeRemove { .. }
        | crate::scl::CanonicalLine::ListNodes
        | crate::scl::CanonicalLine::ListEdges => true,
        crate::scl::CanonicalLine::Stats { graph: None } => true,
        crate::scl::CanonicalLine::ListTypes
        | crate::scl::CanonicalLine::ListRelations
        | crate::scl::CanonicalLine::ListGraphs
        | crate::scl::CanonicalLine::Help { .. }
        | crate::scl::CanonicalLine::Stats { graph: Some(_) } => false,
    }
}

pub(crate) fn graph_required_message() -> &'static str {
    "graph is required: supply the top-level `graph` argument, add `use <graph>`, or prefix canonical syntax with `kg <graph> ...`"
}

/// Resolve the graph for a typed MCP read (`kg_find` / `kg_get`).
///
/// Priority: an explicit nonblank `graph` argument, then a nonempty
/// `KG_DEFAULT_GRAPH`, then `default_graph` in the nearest `.kg.toml`
/// (discovered from the server startup cwd). A provided blank argument is
/// rejected instead of falling back; an explicit graph that does not exist
/// resolves here and fails as not_found in the store, never as a fallback
/// to the default. A configured-but-unreadable config is an error, not a
/// silent `graph_required`.
pub(crate) fn resolve_mcp_graph(
    cwd: &std::path::Path,
    explicit: Option<&str>,
) -> crate::app::contract::AppResult<String> {
    let env_default = std::env::var("KG_DEFAULT_GRAPH").ok();
    resolve_mcp_graph_with_env(cwd, explicit, env_default.as_deref())
}

fn resolve_mcp_graph_with_env(
    cwd: &std::path::Path,
    explicit: Option<&str>,
    env_default: Option<&str>,
) -> crate::app::contract::AppResult<String> {
    use crate::app::contract::AppError;

    if let Some(raw) = explicit {
        let graph = raw.trim();
        if graph.is_empty() {
            return Err(AppError::invalid_argument(
                "graph must not be blank: supply a graph name, omit `graph` to use the \
                 configured default, or configure KG_DEFAULT_GRAPH / default_graph in .kg.toml",
            ));
        }
        return Ok(graph.to_owned());
    }

    if let Some(graph) = env_default.map(str::trim).filter(|graph| !graph.is_empty()) {
        return Ok(graph.to_owned());
    }

    match crate::config::KgConfig::discover(cwd) {
        Ok(Some((_, config))) => {
            if let Some(graph) = config
                .default_graph
                .as_deref()
                .map(str::trim)
                .filter(|graph| !graph.is_empty())
            {
                return Ok(graph.to_owned());
            }
        }
        Ok(None) => {}
        Err(error) => {
            return Err(AppError::io(format!(
                "failed to load MCP default graph configuration: {error:#}"
            )));
        }
    }

    Err(AppError::graph_required(
        "graph is required: supply the `graph` argument, set KG_DEFAULT_GRAPH, or \
         configure default_graph in .kg.toml",
    ))
}

/// Recovery example for unsupported shorthand forms that look canonical but
/// are not grammar: `graph use <name>` and bare `graph stats`. Returns one
/// minimal valid current tool call; the form itself is never rewritten or
/// executed automatically.
pub(crate) fn unsupported_graph_form_example(trimmed: &str) -> Option<serde_json::Value> {
    if trimmed == "graph stats" {
        return Some(serde_json::json!({
            "tool": "kg",
            "arguments": { "graph": "<graph>", "script": "stats" },
        }));
    }
    let name = trimmed.strip_prefix("graph use ")?.trim();
    if !name.is_empty()
        && !name.contains(char::is_whitespace)
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Some(serde_json::json!({
            "tool": "kg",
            "arguments": { "script": format!("use {name}; stats") },
        }));
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanonicalScope {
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

pub(crate) struct NormalizedCanonicalArgs {
    pub(crate) args: Vec<String>,
    pub(crate) global_options: Vec<String>,
    pub(crate) graph_options: Vec<String>,
    pub(crate) has_graph_wrapper: bool,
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

pub(crate) fn normalize_canonical_args(mut tokens: Vec<String>) -> NormalizedCanonicalArgs {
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
pub(crate) fn classify_canonical_scope(
    args: &[String],
    has_explicit_prefix: bool,
) -> CanonicalScope {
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

/// Redact sensitive option values before exposing argv in optional debug data.
pub(crate) fn redact_cli_args(args: &[String]) -> Vec<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn explicit_graph_prefix_is_not_a_scope_fragment() {
        let args = ["fridge", "node", "find", "query"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(
            classify_canonical_scope(&args, false),
            CanonicalScope::ExplicitGraph
        );
    }

    #[test]
    fn bare_graph_command_is_graph_scoped() {
        let args = ["node", "find", "query"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(
            classify_canonical_scope(&args, false),
            CanonicalScope::GraphScoped
        );
    }

    #[test]
    fn global_list_stays_global_without_list_options() {
        let args = ["list"].into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            classify_canonical_scope(&args, false),
            CanonicalScope::Global
        );
    }

    #[test]
    fn unsupported_graph_forms_have_recovery_examples() {
        let use_example = unsupported_graph_form_example("graph use host").expect("graph use form");
        assert_eq!(use_example["arguments"]["script"], "use host; stats");

        let stats_example =
            unsupported_graph_form_example("graph stats").expect("graph stats form");
        assert_eq!(stats_example["arguments"]["script"], "stats");

        assert!(unsupported_graph_form_example("graph fridge stats").is_none());
        assert!(unsupported_graph_form_example("graph use").is_none());
        assert!(unsupported_graph_form_example("kg graph fridge stats").is_none());
    }

    #[test]
    fn resolve_mcp_graph_prefers_explicit_then_env_then_config() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(
            dir.path().join(".kg.toml"),
            "default_graph = \"from_config\"\n",
        )
        .expect("write config");

        assert_eq!(
            resolve_mcp_graph_with_env(dir.path(), Some(" explicit "), Some("from_env")).unwrap(),
            "explicit"
        );
        assert_eq!(
            resolve_mcp_graph_with_env(dir.path(), None, Some("from_env")).unwrap(),
            "from_env"
        );
        // Blank env is unset, so the config default applies.
        assert_eq!(
            resolve_mcp_graph_with_env(dir.path(), None, Some("  ")).unwrap(),
            "from_config"
        );
        assert_eq!(
            resolve_mcp_graph_with_env(dir.path(), None, None).unwrap(),
            "from_config"
        );
    }

    #[test]
    fn resolve_mcp_graph_rejects_blank_explicit_and_reports_missing() {
        let dir = tempfile::tempdir().expect("temp dir");

        let blank =
            resolve_mcp_graph_with_env(dir.path(), Some("   "), Some("from_env")).unwrap_err();
        assert_eq!(blank.category.as_str(), "invalid_argument");

        let missing = resolve_mcp_graph_with_env(dir.path(), None, None).unwrap_err();
        assert_eq!(missing.category.as_str(), "graph_required");

        // Malformed config is an error when consulted, never a silent
        // fallback to another graph.
        std::fs::write(dir.path().join(".kg.toml"), "default_graph = [\n").expect("write config");
        let broken = resolve_mcp_graph_with_env(dir.path(), None, None).unwrap_err();
        assert_eq!(broken.category.as_str(), "io");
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
}
