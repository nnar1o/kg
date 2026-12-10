//! Typed MCP read tools (`kg_find` / `kg_get`).
//!
//! These adapters share the existing search/get execution boundary: one
//! read-only [`SearchSession`](crate::search::SearchSession) snapshot per
//! request, no SCL string interpolation, no second ranker, and no graph or
//! access-log writes. Text and `structuredContent` are derived from the
//! same DTO by the caller in `kg-mcp`.

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::app::contract::{AppError, AppResult, ErrorReason, Recovery, RecoveryAction};
use crate::app::graph_node_edge::{parse_match_mode, resolve_existing_node_id};
use crate::graph::Node;
use crate::mcp::scope::{ScopeError, graph_required_message, initial_graph};
use crate::search::{
    MatchMode, QuerySpec, ScoreOrigin, SearchOptions, SearchRequest, SearchSession,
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
    #[schemars(description = "Match mode: ranked (default), any, all, phrase, exact-id.")]
    pub match_mode: Option<String>,
    #[schemars(description = "Include Feature (metadata) nodes, which are hidden by default.")]
    pub include_features: Option<bool>,
    #[schemars(description = "Hit detail: compact (default) or full.")]
    pub detail: Option<String>,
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
    #[schemars(description = "Node detail: compact (default) or full.")]
    pub detail: Option<String>,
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

/// One `kg_find` hit, enriched from the same snapshot that ranked it.
#[derive(Debug, Clone, Serialize)]
pub struct FindHitDto {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub score: Option<i64>,
    pub origin: Option<ScoreOrigin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
}

/// Successful `kg_find` result.
#[derive(Debug, Clone, Serialize)]
pub struct FindResponseDto {
    pub status: &'static str,
    pub graph: String,
    pub matched_total: usize,
    pub total: usize,
    pub returned: usize,
    pub offset: usize,
    pub hits: Vec<FindHitDto>,
    /// True when another page exists (`next_offset` is set).
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

/// One attached note in a full `kg_get` result.
#[derive(Debug, Clone, Serialize)]
pub struct NoteDto {
    pub id: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub created_at: String,
}

/// One incident edge in a full `kg_get` result (direct only, no recursion).
#[derive(Debug, Clone, Serialize)]
pub struct RelationDto {
    pub relation: String,
    pub source_id: String,
    pub target_id: String,
}

/// The node object of a `kg_get` result. Compact carries the direct
/// description and at most two stored facts; full adds supported node
/// metadata, aliases, all facts, sources, attached notes and incident
/// relations.
#[derive(Debug, Clone, Serialize)]
pub struct NodeDto {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub node_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_area: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub importance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<NoteDto>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relations: Option<Vec<RelationDto>>,
}

/// Successful `kg_get` result.
#[derive(Debug, Clone, Serialize)]
pub struct GetResponseDto {
    pub status: &'static str,
    pub graph: String,
    pub node: NodeDto,
    /// True when compact detail omitted stored facts beyond the first two.
    pub truncated: bool,
}

/// Typed error body shared by both tools; `graph` is present once graph
/// resolution succeeded.
#[derive(Debug, Clone, Serialize)]
pub struct ErrorResponseDto {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<String>,
    pub error: ErrorBodyDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorBodyDto {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<crate::app::contract::ErrorReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<crate::app::contract::Recovery>,
}

fn error_dto(error: AppError, graph: Option<String>) -> Box<ErrorResponseDto> {
    Box::new(ErrorResponseDto {
        status: "error",
        graph,
        error: ErrorBodyDto {
            code: error.category.as_str().to_owned(),
            message: error.message.clone(),
            reason: error.reason,
            recovery: error.recovery.as_deref().cloned(),
        },
    })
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
) -> Result<(String, SearchSession), Box<ErrorResponseDto>> {
    let graph = match resolve_graph(args_graph, instance_default) {
        Ok(graph) => graph,
        Err(error) => return Err(error_dto(error, None)),
    };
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
            Err(error_dto(error, Some(graph)))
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

    Ok(ValidatedFind {
        query: query.to_owned(),
        limit: limit as usize,
        offset,
        match_mode: parse_match_mode(args.match_mode.as_deref())?,
        include_features: args.include_features.unwrap_or(false),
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

fn hit_dto(
    node: &Node,
    score: Option<i64>,
    origin: Option<ScoreOrigin>,
    detail: Detail,
) -> FindHitDto {
    let (facts, aliases) = match detail {
        Detail::Full => (
            (!node.properties.key_facts.is_empty()).then(|| node.properties.key_facts.clone()),
            (!node.properties.alias.is_empty()).then(|| node.properties.alias.clone()),
        ),
        Detail::Compact => (None, None),
    };
    FindHitDto {
        id: node.id.clone(),
        name: node.name.clone(),
        node_type: node.r#type.clone(),
        score,
        origin,
        description: non_empty(&node.properties.description),
        facts,
        aliases,
    }
}

/// Run `kg_find`: validate literally, resolve the graph once, evaluate one
/// snapshot once, and enrich hits from that same snapshot.
pub fn run_find(
    cwd: &Path,
    instance_default: Option<&str>,
    args: FindArgs,
) -> Result<FindResponseDto, Box<ErrorResponseDto>> {
    let validated = match validate_find(&args) {
        Ok(validated) => validated,
        Err(error) => return Err(error_dto(error, None)),
    };
    let (graph, mut session) = open_readonly(cwd, args.graph.as_deref(), instance_default)?;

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
        Err(error) => return Err(error_dto(error, Some(graph))),
    };
    let page = &response.pages[0];
    let snapshot = session.snapshot();
    let hits: Vec<FindHitDto> = page
        .hits
        .iter()
        .filter_map(|hit| {
            snapshot
                .node(&hit.id)
                .map(|node| hit_dto(node, hit.score, hit.origin, validated.detail))
        })
        .collect();

    let next_offset = page
        .offset
        .checked_add(page.returned)
        .filter(|next| *next < page.total);
    Ok(FindResponseDto {
        status: "ok",
        graph,
        matched_total: page.matched_total,
        total: page.total,
        returned: page.returned,
        offset: page.offset,
        hits,
        truncated: next_offset.is_some(),
        next_offset,
    })
}

/// Run `kg_get`: shared normalized id resolution on one read-only snapshot,
/// with notes and incident relations from that same snapshot.
pub fn run_get(
    cwd: &Path,
    instance_default: Option<&str>,
    args: GetArgs,
) -> Result<GetResponseDto, Box<ErrorResponseDto>> {
    let raw_id = args.id.trim();
    if raw_id.is_empty() {
        return Err(error_dto(
            AppError::invalid_argument("id must not be blank"),
            None,
        ));
    }
    let detail = match parse_detail(args.detail.as_deref()) {
        Ok(detail) => detail,
        Err(error) => return Err(error_dto(error, None)),
    };
    let (graph, session) = open_readonly(cwd, args.graph.as_deref(), instance_default)?;
    let snapshot = session.snapshot();

    let id = resolve_existing_node_id(snapshot.graph(), raw_id);
    let Some(node) = snapshot.node(&id) else {
        return Err(error_dto(
            AppError::node_not_found(format!("node not found: {id}")),
            Some(graph),
        ));
    };

    let (facts, truncated) = match detail {
        Detail::Compact => (
            (!node.properties.key_facts.is_empty())
                .then(|| node.properties.key_facts.iter().take(2).cloned().collect()),
            node.properties.key_facts.len() > 2,
        ),
        Detail::Full => (
            (!node.properties.key_facts.is_empty()).then(|| node.properties.key_facts.clone()),
            false,
        ),
    };

    let (
        sources,
        aliases,
        domain_area,
        provenance,
        confidence,
        importance,
        created_at,
        valid_from,
        valid_to,
        notes,
        relations,
    ) = match detail {
        Detail::Compact => (
            None, None, None, None, None, None, None, None, None, None, None,
        ),
        Detail::Full => {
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
            (
                (!node.source_files.is_empty()).then(|| node.source_files.clone()),
                (!node.properties.alias.is_empty()).then(|| node.properties.alias.clone()),
                non_empty(&node.properties.domain_area),
                non_empty(&node.properties.provenance),
                node.properties.confidence,
                Some(node.properties.importance),
                non_empty(&node.properties.created_at),
                non_empty(&node.properties.valid_from),
                non_empty(&node.properties.valid_to),
                (!notes.is_empty()).then_some(notes),
                (!relations.is_empty()).then_some(relations),
            )
        }
    };

    Ok(GetResponseDto {
        status: "ok",
        truncated,
        graph,
        node: NodeDto {
            id: node.id.clone(),
            name: node.name.clone(),
            node_type: node.r#type.clone(),
            description: non_empty(&node.properties.description),
            facts,
            sources,
            aliases,
            domain_area,
            provenance,
            confidence,
            importance,
            created_at,
            valid_from,
            valid_to,
            notes,
            relations,
        },
    })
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
        }
    }

    #[test]
    fn validate_rejects_blank_and_oversized_query() {
        assert_eq!(
            validate_find(&find_args("  "))
                .unwrap_err()
                .category
                .as_str(),
            "invalid_argument"
        );
        let long = "x".repeat(MAX_QUERY_BYTES + 1);
        assert_eq!(
            validate_find(&find_args(&long))
                .unwrap_err()
                .category
                .as_str(),
            "invalid_argument"
        );
        assert!(validate_find(&find_args(&"x".repeat(MAX_QUERY_BYTES))).is_ok());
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
                validate_find(&args).unwrap_err().category.as_str(),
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
            assert!(validate_find(&args).is_ok());
        } else {
            assert_eq!(
                validate_find(&args).unwrap_err().category.as_str(),
                "invalid_argument"
            );
        }
    }

    #[test]
    fn validate_parses_match_and_detail() {
        let mut args = find_args("fridge");
        args.match_mode = Some("exact-id".to_owned());
        args.detail = Some("full".to_owned());
        let validated = validate_find(&args).unwrap();
        assert_eq!(validated.match_mode, MatchMode::ExactId);
        assert_eq!(validated.detail, Detail::Full);
        assert_eq!(validated.limit, DEFAULT_LIMIT as usize);
        assert!(!validated.include_features);

        args.match_mode = Some("bogus".to_owned());
        assert_eq!(
            validate_find(&args).unwrap_err().category.as_str(),
            "invalid_argument"
        );
    }
}
