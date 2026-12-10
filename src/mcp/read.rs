//! Typed MCP read tools (`kg_find` / `kg_get`).
//!
//! These adapters share the existing search/get execution boundary: one
//! read-only [`SearchSession`](crate::search::SearchSession) snapshot per
//! request, no SCL string interpolation, no second ranker, and no graph or
//! access-log writes. Candidate data is packed into one budgeted DTO in
//! [`crate::mcp::read_budget`]; text and `structuredContent` are the same
//! compact JSON representation.

use std::path::Path;

use rmcp::model::CallToolResult;
use schemars::JsonSchema;
use serde::Deserialize;

use crate::app::contract::{AppError, AppResult, ErrorReason, Recovery, RecoveryAction};
use crate::app::graph_node_edge::{parse_match_mode, resolve_existing_node_id};
use crate::graph::Node;
use crate::mcp::read_budget::{
    DEFAULT_FIND_BUDGET_BYTES, DEFAULT_GET_BUDGET_BYTES, FindCandidate, FindPage, GetCandidate,
    GetPage, NoteDto, RelationDto, error_result, pack_find, pack_get, resolve_budget, typed_result,
};
use crate::mcp::scope::{ScopeError, graph_required_message, initial_graph};
use crate::search::{
    MatchMode, MatchReason, QuerySpec, ScoreOrigin, SearchOptions, SearchRequest, SearchSession,
};

/// Maximum literal query size in UTF-8 bytes, checked before any graph work.
pub const MAX_QUERY_BYTES: usize = 512;
/// Largest accepted `kg_find` page size.
pub const MAX_LIMIT: i64 = 20;
/// Default `kg_find` page size.
pub const DEFAULT_LIMIT: i64 = 5;

/// Typed arguments for `kg_find`. Wrong types and unknown fields fail
/// decoding at the MCP boundary; value errors are typed `invalid_argument`
/// tool errors from here.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindArgs {
    #[schemars(
        description = "Literal search text (trimmed, nonempty, at most 512 UTF-8 bytes). \
         Treated as data, never parsed as a script."
    )]
    pub query: String,
    #[schemars(description = "Graph name. Omit to use the configured MCP default \
         (KG_DEFAULT_GRAPH or default_graph in .kg.toml).")]
    pub graph: Option<String>,
    #[schemars(description = "Maximum hits to return, 1..=20 (default 5).")]
    pub limit: Option<i64>,
    #[schemars(description = "Nonnegative page offset (default 0).")]
    pub offset: Option<i64>,
    #[serde(rename = "match", default)]
    #[schemars(description = "Match mode: agent (default), ranked, any, all, phrase, exact-id.")]
    pub match_mode: Option<String>,
    #[schemars(
        description = "Include Feature nodes (default true in agent mode, false otherwise; \
         an explicit value always wins)."
    )]
    pub include_features: Option<bool>,
    #[schemars(
        description = "Hit detail: compact (default) or full. Compact carries identity \
         and a bounded description; full additionally carries stored facts and aliases."
    )]
    pub detail: Option<String>,
    #[schemars(
        description = "Maximum UTF-8 bytes of the complete compact JSON tool result, including \
         both text and structuredContent copies, 512..=16384 (default 1200). Bytes are not tokens."
    )]
    pub budget_bytes: Option<i64>,
}

/// Typed arguments for `kg_get`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetArgs {
    #[schemars(
        description = "Canonical node id, e.g. concept:fridge. Existing CLI get normalization applies."
    )]
    pub id: String,
    #[schemars(description = "Graph name. Omit to use the configured MCP default \
         (KG_DEFAULT_GRAPH or default_graph in .kg.toml).")]
    pub graph: Option<String>,
    #[schemars(
        description = "Node detail: compact (default) or full. Compact carries identity, \
         a bounded description, up to two facts and one source; full adds the remaining stored fields."
    )]
    pub detail: Option<String>,
    #[schemars(
        description = "Maximum UTF-8 bytes of the complete compact JSON tool result, including \
         both text and structuredContent copies, 512..=16384 (default 3000). Bytes are not tokens."
    )]
    pub budget_bytes: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detail {
    Compact,
    Full,
}

fn parse_detail(raw: Option<&str>) -> AppResult<Detail> {
    match raw.unwrap_or("compact") {
        "compact" => Ok(Detail::Compact),
        "full" => Ok(Detail::Full),
        other => Err(AppError::invalid_argument(format!(
            "invalid detail: {other} (expected compact or full)"
        ))),
    }
}

/// Resolve one typed-read graph through the shared scope boundary: a
/// nonblank explicit `graph` wins, otherwise the server's immutable
/// instance default (startup `--graph` > `KG_DEFAULT_GRAPH` > nearest
/// `.kg.toml` `default_graph`, resolved once by the server). A supplied
/// blank graph is `invalid_argument`, never a silent fallback; no graph
/// at all is `graph_required`.
fn resolve_graph(explicit: Option<&str>, instance_default: Option<&str>) -> AppResult<String> {
    match initial_graph(explicit, instance_default) {
        Ok(Some(graph)) => Ok(graph),
        Ok(None) => Err(AppError::graph_required(graph_required_message())),
        Err(ScopeError::BlankGraph) => Err(AppError::invalid_argument(
            "graph must not be blank: supply a graph name, omit `graph` to use the \
             configured default, or configure --graph / KG_DEFAULT_GRAPH / \
             default_graph in .kg.toml",
        )),
    }
}

fn open_readonly(
    cwd: &Path,
    args_graph: Option<&str>,
    instance_default: Option<&str>,
) -> Result<(String, SearchSession), (AppError, Option<String>)> {
    let graph = resolve_graph(args_graph, instance_default).map_err(|error| (error, None))?;
    match SearchSession::open_readonly(cwd, &graph, false) {
        Ok(session) => Ok((graph, session)),
        Err(mut error) => {
            // A missing explicit graph carries the same bounded inventory
            // hints as the script path, so a typed read can be repaired once
            // without guessing a graph name.
            if error.reason == Some(ErrorReason::GraphNotFound) {
                error.recovery = Some(Box::new(crate::mcp::script::graph_hint_recovery(
                    Recovery::new(RecoveryAction::SelectGraph),
                    cwd,
                )));
            }
            Err((error, Some(graph)))
        }
    }
}

#[derive(Debug)]
struct ValidatedFind {
    query: String,
    limit: usize,
    offset: usize,
    match_mode: MatchMode,
    include_features: bool,
    detail: Detail,
}

fn validate_find(args: &FindArgs) -> AppResult<ValidatedFind> {
    let query = args.query.trim();
    if query.is_empty() {
        return Err(AppError::invalid_argument(
            "query must not be blank: supply literal search text, e.g. \"fridge\"",
        ));
    }
    if query.len() > MAX_QUERY_BYTES {
        return Err(AppError::invalid_argument(format!(
            "query is {} UTF-8 bytes, maximum is {MAX_QUERY_BYTES}",
            query.len()
        )));
    }

    let limit = args.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(AppError::invalid_argument(format!(
            "limit must be between 1 and {MAX_LIMIT}, got {limit}"
        )));
    }

    let offset = args.offset.unwrap_or(0);
    if offset < 0 {
        return Err(AppError::invalid_argument(format!(
            "offset must be nonnegative, got {offset}"
        )));
    }
    let offset = usize::try_from(offset)
        .map_err(|_| AppError::invalid_argument("offset is too large for this platform"))?;
    // Checked paging arithmetic: offset + limit must not overflow.
    offset
        .checked_add(limit as usize)
        .ok_or_else(|| AppError::invalid_argument("offset + limit overflows"))?;

    // Omitted match selects the precise agent mode; an explicit mode keeps
    // its previous semantics (explicit ranked therefore stays ranked).
    let match_mode = match args.match_mode.as_deref() {
        Some(raw) => parse_match_mode(Some(raw))?,
        None => MatchMode::Agent,
    };
    Ok(ValidatedFind {
        query: query.to_owned(),
        limit: limit as usize,
        offset,
        match_mode,
        include_features: args
            .include_features
            .unwrap_or(match_mode == MatchMode::Agent),
        detail: parse_detail(args.detail.as_deref())?,
    })
}

fn non_empty(value: &str) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(value.to_owned())
    }
}

fn find_candidate(
    node: &Node,
    score: Option<i64>,
    origin: Option<ScoreOrigin>,
    match_reason: Option<MatchReason>,
) -> FindCandidate {
    FindCandidate {
        id: node.id.clone(),
        name: node.name.clone(),
        node_type: node.r#type.clone(),
        score,
        origin,
        match_reason,
        description: node.properties.description.clone(),
        facts: node.properties.key_facts.clone(),
        aliases: node.properties.alias.clone(),
    }
}

/// Run `kg_find`: validate literally, resolve the graph once, evaluate one
/// snapshot once, and pack ranked hits from that same snapshot.
pub fn run_find(cwd: &Path, instance_default: Option<&str>, args: FindArgs) -> CallToolResult {
    let budget = match resolve_budget(args.budget_bytes, DEFAULT_FIND_BUDGET_BYTES) {
        Ok(budget) => budget,
        Err(error) => return error_result(error, None, DEFAULT_FIND_BUDGET_BYTES),
    };
    let validated = match validate_find(&args) {
        Ok(validated) => validated,
        Err(error) => return error_result(error, None, budget),
    };
    let (graph, mut session) = match open_readonly(cwd, args.graph.as_deref(), instance_default) {
        Ok(opened) => opened,
        Err((error, graph)) => return error_result(error, graph, budget),
    };

    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: validated.query,
            offset: validated.offset,
        }],
        options: SearchOptions {
            match_mode: validated.match_mode,
            limit: validated.limit,
            include_features: validated.include_features,
            ..SearchOptions::default()
        },
    };
    let response = match session.search(&request) {
        Ok(response) => response,
        Err(error) => return error_result(error, Some(graph), budget),
    };
    let page = &response.pages[0];
    let snapshot = session.snapshot();
    let candidates: Vec<FindCandidate> = page
        .hits
        .iter()
        .filter_map(|hit| {
            snapshot
                .node(&hit.id)
                .map(|node| find_candidate(node, hit.score, hit.origin, hit.match_reason))
        })
        .collect();

    let packed = pack_find(
        FindPage {
            graph: graph.clone(),
            matched_total: page.matched_total,
            total: page.total,
            offset: page.offset,
            budget,
            full: validated.detail == Detail::Full,
        },
        candidates,
    );
    match packed {
        Ok(dto) => typed_result(&dto, false),
        Err(error) => error_result(error, Some(graph), budget),
    }
}

/// Run `kg_get`: shared normalized id resolution on one read-only snapshot,
/// with notes and incident relations from that same snapshot.
pub fn run_get(cwd: &Path, instance_default: Option<&str>, args: GetArgs) -> CallToolResult {
    let budget = match resolve_budget(args.budget_bytes, DEFAULT_GET_BUDGET_BYTES) {
        Ok(budget) => budget,
        Err(error) => return error_result(error, None, DEFAULT_GET_BUDGET_BYTES),
    };
    let raw_id = args.id.trim();
    if raw_id.is_empty() {
        return error_result(
            AppError::invalid_argument("id must not be blank"),
            None,
            budget,
        );
    }
    let detail = match parse_detail(args.detail.as_deref()) {
        Ok(detail) => detail,
        Err(error) => return error_result(error, None, budget),
    };
    let (graph, session) = match open_readonly(cwd, args.graph.as_deref(), instance_default) {
        Ok(opened) => opened,
        Err((error, graph)) => return error_result(error, graph, budget),
    };
    let snapshot = session.snapshot();

    let id = resolve_existing_node_id(snapshot.graph(), raw_id);
    let Some(node) = snapshot.node(&id) else {
        return error_result(
            AppError::node_not_found(format!("node not found: {id}")),
            Some(graph),
            budget,
        );
    };

    let notes: Vec<NoteDto> = snapshot
        .notes_for(&node.id)
        .iter()
        .map(|note| NoteDto {
            id: note.id.clone(),
            body: note.body.clone(),
            tags: note.tags.clone(),
            author: note.author.clone(),
            created_at: note.created_at.clone(),
        })
        .collect();
    let graph_file = snapshot.graph();
    let relations: Vec<RelationDto> = snapshot
        .incident_edges(&node.id)
        .iter()
        .filter_map(|idx| graph_file.edges.get(*idx))
        .map(|edge| RelationDto {
            relation: edge.relation.clone(),
            source_id: edge.source_id.clone(),
            target_id: edge.target_id.clone(),
        })
        .collect();

    let candidate = GetCandidate {
        id: node.id.clone(),
        name: node.name.clone(),
        node_type: node.r#type.clone(),
        description: node.properties.description.clone(),
        facts: node.properties.key_facts.clone(),
        sources: node.source_files.clone(),
        aliases: node.properties.alias.clone(),
        domain_area: non_empty(&node.properties.domain_area),
        provenance: non_empty(&node.properties.provenance),
        confidence: node.properties.confidence,
        importance: node.properties.importance,
        created_at: non_empty(&node.properties.created_at),
        valid_from: non_empty(&node.properties.valid_from),
        valid_to: non_empty(&node.properties.valid_to),
        notes,
        relations,
    };

    match pack_get(
        GetPage {
            graph: graph.clone(),
            budget,
            full: detail == Detail::Full,
        },
        candidate,
    ) {
        Ok(dto) => typed_result(&dto, false),
        Err(error) => error_result(error, Some(graph), budget),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_graph_prefers_explicit_then_instance_default() {
        assert_eq!(
            resolve_graph(Some(" explicit "), Some("from_env")).unwrap(),
            "explicit"
        );
        assert_eq!(resolve_graph(None, Some("from_env")).unwrap(), "from_env");
        // Blank explicit is an error, never a fallback to the default.
        let blank = resolve_graph(Some("   "), Some("from_env")).unwrap_err();
        assert_eq!(blank.category.as_str(), "invalid_argument");
        let missing = resolve_graph(None, None).unwrap_err();
        assert_eq!(missing.category.as_str(), "graph_required");
    }

    fn find_args(query: &str) -> FindArgs {
        FindArgs {
            query: query.to_owned(),
            graph: None,
            limit: None,
            offset: None,
            match_mode: None,
            include_features: None,
            detail: None,
            budget_bytes: None,
        }
    }

    fn validate(args: &FindArgs) -> AppResult<ValidatedFind> {
        validate_find(args)
    }

    #[test]
    fn validate_rejects_blank_and_oversized_query() {
        assert_eq!(
            validate(&find_args("  ")).unwrap_err().category.as_str(),
            "invalid_argument"
        );
        let long = "x".repeat(MAX_QUERY_BYTES + 1);
        assert_eq!(
            validate(&find_args(&long)).unwrap_err().category.as_str(),
            "invalid_argument"
        );
        assert!(validate(&find_args(&"x".repeat(MAX_QUERY_BYTES))).is_ok());
    }

    #[test]
    fn validate_rejects_out_of_range_limit_and_offset() {
        for (limit, offset) in [
            (Some(0), None),
            (Some(21), None),
            (Some(-1), None),
            (None, Some(-2)),
        ] {
            let mut args = find_args("fridge");
            args.limit = limit;
            args.offset = offset;
            assert_eq!(
                validate(&args).unwrap_err().category.as_str(),
                "invalid_argument",
                "limit={limit:?} offset={offset:?}"
            );
        }
        // A huge (but representable) offset is a valid empty page, not an
        // error; conversion/checked-add guards handle narrower platforms.
        let mut args = find_args("fridge");
        args.limit = Some(MAX_LIMIT);
        args.offset = Some(i64::MAX);
        if usize::BITS == 64 {
            assert!(validate(&args).is_ok());
        } else {
            assert_eq!(
                validate(&args).unwrap_err().category.as_str(),
                "invalid_argument"
            );
        }
    }

    #[test]
    fn validate_parses_match_and_detail() {
        let mut args = find_args("fridge");
        args.match_mode = Some("exact-id".to_owned());
        args.detail = Some("full".to_owned());
        let validated = validate(&args).unwrap();
        assert_eq!(validated.match_mode, MatchMode::ExactId);
        assert_eq!(validated.detail, Detail::Full);
        assert_eq!(validated.limit, DEFAULT_LIMIT as usize);
        assert!(!validated.include_features);

        args.match_mode = Some("bogus".to_owned());
        assert_eq!(
            validate(&args).unwrap_err().category.as_str(),
            "invalid_argument"
        );
    }

    #[test]
    fn omitted_match_defaults_to_agent_with_features() {
        // Omitted match: agent mode, Features included by default.
        let validated = validate(&find_args("fridge")).unwrap();
        assert_eq!(validated.match_mode, MatchMode::Agent);
        assert!(validated.include_features);

        // Explicit ranked keeps the previous behavior exactly.
        let mut args = find_args("fridge");
        args.match_mode = Some("ranked".to_owned());
        let validated = validate(&args).unwrap();
        assert_eq!(validated.match_mode, MatchMode::Ranked);
        assert!(!validated.include_features);

        // Explicit agent also includes Features by default.
        args.match_mode = Some("agent".to_owned());
        let validated = validate(&args).unwrap();
        assert_eq!(validated.match_mode, MatchMode::Agent);
        assert!(validated.include_features);

        // An explicit include_features=false always wins, in any mode.
        args.include_features = Some(false);
        let validated = validate(&args).unwrap();
        assert!(!validated.include_features);

        // An explicit include_features=true wins in ranked mode too.
        args.match_mode = Some("ranked".to_owned());
        args.include_features = Some(true);
        let validated = validate(&args).unwrap();
        assert_eq!(validated.match_mode, MatchMode::Ranked);
        assert!(validated.include_features);
    }
}
