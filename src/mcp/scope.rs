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

/// Why a request's initial graph scope cannot be resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScopeError {
    /// A graph argument was supplied but is blank; never fall back silently.
    BlankGraph,
}

/// Resolve a request's initial graph: an explicitly supplied request graph
/// wins, otherwise the server's immutable instance default applies. A
/// supplied blank graph is an error rather than a silent fallback.
pub(crate) fn initial_graph(
    requested: Option<&str>,
    instance_default: Option<&str>,
) -> Result<Option<String>, ScopeError> {
    match requested {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Err(ScopeError::BlankGraph)
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        }
        None => Ok(instance_default.and_then(|default| {
            let trimmed = default.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        })),
    }
}

pub(crate) fn graph_required_message() -> &'static str {
    "graph is required: supply the top-level `graph` argument, add `use <graph>`, prefix canonical syntax with `kg <graph> ...`, or configure an instance default (`--graph`, `KG_DEFAULT_GRAPH`, or `default_graph` in `.kg.toml`)"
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
    fn initial_graph_prefers_request_then_instance_default() {
        assert_eq!(
            initial_graph(Some(" b "), Some("a")),
            Ok(Some("b".to_owned()))
        );
        assert_eq!(initial_graph(None, Some("a")), Ok(Some("a".to_owned())));
        assert_eq!(initial_graph(None, None), Ok(None));
        assert_eq!(initial_graph(None, Some("  ")), Ok(None));
    }

    #[test]
    fn initial_graph_rejects_provided_blank_graph() {
        assert_eq!(
            initial_graph(Some(""), Some("a")),
            Err(ScopeError::BlankGraph)
        );
        assert_eq!(
            initial_graph(Some(" \t "), Some("a")),
            Err(ScopeError::BlankGraph)
        );
        assert_eq!(initial_graph(Some("  "), None), Err(ScopeError::BlankGraph));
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
