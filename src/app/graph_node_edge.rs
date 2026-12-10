#![allow(clippy::useless_conversion)]

use std::path::{Path, PathBuf};

use csv::ReaderBuilder;

use crate::access_log;
use crate::app::contract::{
    AppError, AppResult, BatchCounts, FindResult, GetResult, MutationKind, MutationResult,
    ResultData, TextResult,
};
use crate::cli::{
    AddEdgeArgs, AddEdgeBatchArgs, AddNodeArgs, EdgeCommand, ModifyNodeArgs, NodeCommand,
    RemoveEdgeArgs,
};
use crate::graph::{Edge, EdgeProperties, GraphFile, Node, NodeProperties};
use crate::ops::{add_edge, add_node, modify_node, remove_edge, remove_node};
use crate::output;
use crate::schema::GraphSchema;
use crate::storage::{GraphStore, load_graph_index};
use crate::time_util;
use crate::vectors;

pub(crate) struct GraphCommandContext<'a> {
    pub(crate) graph_name: &'a str,
    pub(crate) path: &'a Path,
    pub(crate) source_fingerprint: &'a str,
    pub(crate) user_short_uid: &'a str,
    pub(crate) graph_file: &'a mut GraphFile,
    pub(crate) schema: Option<&'a GraphSchema>,
    pub(crate) store: &'a dyn GraphStore,
}

pub(crate) fn execute_node(
    command: NodeCommand,
    context: GraphCommandContext<'_>,
) -> AppResult<ResultData> {
    match command {
        NodeCommand::Find {
            queries,
            limit,
            mode,
            full,
            output_size,
            json,
            debug_score,
            include_metadata,
            tune,
            vector_query,
            match_mode,
            exclude,
            type_filter,
            domain,
            provenance,
            min_importance,
            min_confidence,
            valid_at,
            sort,
            offset,
            exclude_features,
            explain,
        } => {
            let search_requested = match_mode.is_some()
                || !exclude.is_empty()
                || !type_filter.is_empty()
                || domain.is_some()
                || provenance.is_some()
                || min_importance.is_some()
                || min_confidence.is_some()
                || valid_at.is_some()
                || sort.is_some()
                || offset != 0
                || exclude_features
                || explain.is_some();
            if search_requested {
                if mode == crate::cli::FindMode::Vector {
                    return Err(AppError::invalid_argument(
                        "new lexical match flags are not supported with --mode vector",
                    ));
                }
                let tune_value = match tune.as_deref() {
                    Some(raw) => Some(
                        crate::output::FindTune::parse(raw)
                            .ok_or_else(|| AppError::invalid_argument("invalid --tune value"))?,
                    ),
                    None => None,
                };
                let explicit_vector_weight = tune
                    .as_deref()
                    .map(|raw| raw.split(',').any(|part| part.trim().starts_with("vector")))
                    .unwrap_or(false);
                let options = crate::search::SearchOptions {
                    mode: crate::map_find_mode(mode),
                    tune: tune_value,
                    explicit_vector_weight,
                    match_mode: parse_match_mode(match_mode.as_deref())?,
                    exclude: exclude.clone(),
                    filters: crate::search::SearchFilters {
                        types: type_filter.clone(),
                        domain: domain.clone(),
                        provenance: provenance.clone(),
                        min_importance,
                        min_confidence,
                        valid_at: valid_at.clone(),
                    },
                    sort: parse_sort_key(sort.as_deref())?,
                    limit,
                    include_features: !exclude_features,
                    include_metadata,
                    explain: if explain.is_some() {
                        parse_explain_level(explain.as_deref())?
                    } else if debug_score {
                        crate::search::ExplainLevel::Summary
                    } else {
                        crate::search::ExplainLevel::None
                    },
                };
                validate_search_bounds(&options)?;
                let mut session = crate::search::SearchSession::from_graph(
                    context.path.to_path_buf(),
                    context.graph_file.clone(),
                );
                let request = crate::search::SearchRequest {
                    queries: queries
                        .iter()
                        .map(|text| crate::search::QuerySpec {
                            text: text.clone(),
                            offset,
                        })
                        .collect(),
                    options,
                };
                let response = session.search(&request)?;
                let text = render_search_response(&response, json);
                return Ok(ResultData::Search(Box::new(
                    crate::app::contract::SearchResult {
                        response,
                        json,
                        text,
                    },
                )));
            }
            if mode == crate::cli::FindMode::Vector {
                let result = if let Some(query_vec) = vector_query {
                    let vector_path = context
                        .path
                        .parent()
                        .map(|parent| parent.join(".kg.vectors.json"))
                        .unwrap_or_else(|| PathBuf::from(".kg.vectors.json"));
                    if !vector_path.exists() {
                        return Err(AppError::not_found(format!(
                            "vector store not found. Run: kg {} vectors import --input <file.jsonl>",
                            context.graph_name
                        )));
                    }
                    let vector_store = vectors::VectorStore::load(&vector_path)?;
                    let node_ids: Vec<_> = context
                        .graph_file
                        .nodes
                        .iter()
                        .map(|node| node.id.clone())
                        .collect();
                    let results = vector_store.search(&query_vec, &node_ids, limit, 0.0);
                    let mut lines = vec![format!("= vector-search ({} results)", results.len())];
                    for (node_id, score) in &results {
                        if let Some(node) = context.graph_file.node_by_id(node_id) {
                            lines.push(format!(
                                "# {} | {} [{}] ({:.3})",
                                node.id, node.name, node.r#type, score
                            ));
                        }
                    }
                    format!("{}\n", lines.join("\n"))
                } else {
                    return Err(AppError::invalid_argument(
                        "--vector-query required for --mode vector",
                    ));
                };
                return Ok(ResultData::Text(TextResult { text: result }));
            }

            // Load a current index once; a stale or missing cache falls back to
            // building in memory so every query of this request shares it.
            let bm25_index = if matches!(
                mode,
                crate::cli::FindMode::Bm25 | crate::cli::FindMode::Hybrid
            ) {
                load_graph_index(context.path, context.graph_file, context.source_fingerprint)
                    .ok()
                    .flatten()
                    .or_else(|| Some(crate::index::Bm25Index::build(context.graph_file)))
            } else {
                None
            };
            let tune_parsed = if let Some(raw) = tune.as_deref() {
                Some(crate::output::FindTune::parse(raw).ok_or_else(|| {
                    AppError::invalid_argument(
                        "invalid --tune value, expected key=value pairs for bm25,fuzzy,vector",
                    )
                })?)
            } else {
                None
            };

            let find_mode = crate::map_find_mode(mode);
            let timer = access_log::Timer::new();
            // One snapshot context serves every query of this request and is
            // handed to the renderer through the typed result.
            let find_context = std::sync::Arc::new(output::FindContext::build(context.graph_file));
            let evaluations: Vec<output::FindEvaluation> = queries
                .iter()
                .map(|query| {
                    output::evaluate_find_with_context(
                        context.graph_file,
                        &find_context,
                        query,
                        limit,
                        true,
                        include_metadata,
                        find_mode,
                        bm25_index.as_ref(),
                        tune_parsed.as_ref(),
                    )
                })
                .collect();
            let duration_ms = timer.elapsed_ms();

            for evaluation in &evaluations {
                let entry = access_log::AccessLogEntry::new(
                    evaluation.query.clone(),
                    evaluation.rows.len(),
                    duration_ms,
                );
                if let Err(error) = access_log::append_entry(context.path, &entry) {
                    eprintln!("warning: failed to log access: {}", error);
                }
            }
            for node_id in evaluations
                .iter()
                .flat_map(|evaluation| evaluation.rows.iter())
                .map(|row| row.node.id.clone())
            {
                if let Err(error) =
                    access_log::append_hit(context.path, context.user_short_uid, &node_id)
                {
                    eprintln!("warning: failed to log kg hit: {}", error);
                }
            }

            let mut find_result =
                FindResult::from_evaluations(evaluations, full, output_size, debug_score, json);
            find_result.context = Some(find_context);
            Ok(ResultData::Find(find_result))
        }

        NodeCommand::Get {
            id,
            full,
            output_size,
            json,
        } => {
            let id = resolve_existing_node_id(context.graph_file, &id);
            let timer = access_log::Timer::new();
            let index_hint =
                crate::kg_sidecar::lookup_node_line(context.path, &id, context.source_fingerprint);
            let node = if index_hint.is_some() {
                context
                    .graph_file
                    .node_by_id_sorted(&id)
                    .or_else(|| context.graph_file.node_by_id(&id))
            } else {
                context.graph_file.node_by_id(&id)
            }
            .ok_or_else(|| AppError::node_not_found(format!("node not found: {id}")))?;
            let node = node.clone();

            let duration_ms = timer.elapsed_ms();
            let entry = access_log::AccessLogEntry::node_get(id.clone(), duration_ms);
            if let Err(error) = access_log::append_entry(context.path, &entry) {
                eprintln!("warning: failed to log access: {}", error);
            }
            if let Err(error) = access_log::append_hit(context.path, context.user_short_uid, &id) {
                eprintln!("warning: failed to log kg hit: {}", error);
            }

            Ok(ResultData::Get(Box::new(GetResult {
                node,
                full,
                output_size,
                json,
            })))
        }

        NodeCommand::Add(AddNodeArgs {
            id,
            node_type,
            name,
            description,
            domain_area,
            provenance,
            confidence,
            created_at,
            importance,
            fact,
            alias,
            source,
            valid_from,
            valid_to,
        }) => {
            let id = crate::validate::canonicalize_node_id_for_type(&id, &node_type)
                .map_err(AppError::validation)?;
            let description = description.unwrap_or_else(|| name.clone());
            let domain_area = domain_area.unwrap_or_else(|| node_type.to_ascii_lowercase());
            let provenance = provenance.unwrap_or_else(|| "U".to_owned());
            let confidence = confidence.or(Some(0.8));
            let created_at = created_at.unwrap_or_else(time_util::utc_timestamp);
            let source = if source.is_empty() {
                vec!["DOC kg graph node add".to_owned()]
            } else {
                source
            };
            let node = Node {
                id,
                r#type: node_type,
                name,
                properties: NodeProperties {
                    description,
                    domain_area,
                    provenance,
                    confidence,
                    created_at,
                    importance,
                    key_facts: fact,
                    alias,
                    valid_from: valid_from.unwrap_or_default(),
                    valid_to: valid_to.unwrap_or_default(),
                },
                source_files: source,
            };
            add_node(context.graph_file, node)?;

            let node_id = context
                .graph_file
                .nodes
                .last()
                .map(|node| node.id.clone())
                .ok_or_else(|| AppError::internal("node not persisted after add"))?;
            let commit = crate::commit_with_event(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
                "node.add",
                Some(node_id.clone()),
            )?;
            Ok(ResultData::Mutation(
                MutationResult::committed(MutationKind::NodeAdd, vec![node_id.clone()])
                    .with_commit(commit),
            ))
        }

        NodeCommand::Modify(ModifyNodeArgs {
            id,
            node_type,
            name,
            description,
            domain_area,
            provenance,
            confidence,
            created_at,
            importance,
            fact,
            alias,
            source,
            valid_from,
            valid_to,
        }) => {
            let id = resolve_existing_node_id(context.graph_file, &id);

            // Capture old state for diff
            let old_node = context.graph_file.node_by_id(&id).cloned();

            modify_node(
                context.graph_file,
                &id,
                node_type.clone(),
                name.clone(),
                description.clone(),
                domain_area.clone(),
                provenance.clone(),
                confidence,
                created_at.clone(),
                importance,
                fact.clone(),
                alias.clone(),
                source.clone(),
                valid_from.clone(),
                valid_to.clone(),
            )?;
            let commit = crate::commit_with_event(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
                "node.modify",
                Some(id.clone()),
            )?;

            // Build the typed change detail while old and new state are known.
            let mut diff_lines = vec![format!("~ node {id}")];

            if let Some(old) = old_node
                && let Some(new) = context.graph_file.node_by_id(&id)
            {
                // Name diff
                if old.name != new.name {
                    diff_lines.push(format!("- name: {}", old.name));
                    diff_lines.push(format!("+ name: {}", new.name));
                }
                // Description diff
                if old.properties.description != new.properties.description {
                    let old_desc = old.properties.description.lines().next().unwrap_or("");
                    let new_desc = new.properties.description.lines().next().unwrap_or("");
                    if old_desc != new_desc {
                        diff_lines.push(format!("- description: {}", old_desc));
                        diff_lines.push(format!("+ description: {}", new_desc));
                    }
                }
                // Importance diff
                if (old.properties.importance - new.properties.importance).abs() > 0.001 {
                    diff_lines.push(format!("- importance: {}", old.properties.importance));
                    diff_lines.push(format!("+ importance: {}", new.properties.importance));
                }
                // Confidence diff
                let old_conf = old.properties.confidence.unwrap_or(-1.0);
                let new_conf = new.properties.confidence.unwrap_or(-1.0);
                if (old_conf - new_conf).abs() > 0.001 {
                    diff_lines.push(format!(
                        "- confidence: {}",
                        old.properties
                            .confidence
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "none".to_string())
                    ));
                    diff_lines.push(format!(
                        "+ confidence: {}",
                        new.properties
                            .confidence
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "none".to_string())
                    ));
                }
                // valid_from diff
                if old.properties.valid_from != new.properties.valid_from {
                    diff_lines.push(format!("- valid_from: {}", old.properties.valid_from));
                    diff_lines.push(format!("+ valid_from: {}", new.properties.valid_from));
                }
                // valid_to diff
                if old.properties.valid_to != new.properties.valid_to {
                    diff_lines.push(format!("- valid_to: {}", old.properties.valid_to));
                    diff_lines.push(format!("+ valid_to: {}", new.properties.valid_to));
                }
            }

            Ok(ResultData::Mutation(MutationResult {
                operation: MutationKind::NodeModify,
                changed_ids: vec![id],
                removed_edges: 0,
                details: diff_lines.into_iter().skip(1).collect(),
                target: None,
                counts: None,
                commit,
                batch: None,
            }))
        }

        NodeCommand::Rename { from, to } => {
            let from = resolve_existing_node_id(context.graph_file, &from);
            let to = crate::validate::normalize_node_id(&to);
            if context.graph_file.node_by_id(&to).is_some() {
                return Err(AppError::duplicate_id(format!("node already exists: {to}")));
            }
            let Some(node) = context.graph_file.node_by_id_mut(&from) else {
                return Err(AppError::node_not_found(format!("node not found: {from}")));
            };
            node.id = to.clone();
            for edge in &mut context.graph_file.edges {
                if edge.source_id == from {
                    edge.source_id = to.clone();
                }
                if edge.target_id == from {
                    edge.target_id = to.clone();
                }
            }
            for note in &mut context.graph_file.notes {
                if note.node_id == from {
                    note.node_id = to.clone();
                }
            }
            let commit = crate::commit_with_event(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
                "node.rename",
                Some(format!("{from} -> {to}")),
            )?;
            Ok(ResultData::Mutation(MutationResult {
                operation: MutationKind::NodeRename,
                changed_ids: vec![from, to],
                removed_edges: 0,
                details: Vec::new(),
                target: None,
                counts: None,
                commit,
                batch: None,
            }))
        }

        NodeCommand::Remove { id } => {
            let id = resolve_existing_node_id(context.graph_file, &id);
            let removed_edges = remove_node(context.graph_file, &id)?;
            let commit = crate::commit_with_event(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
                "node.remove",
                Some(id.clone()),
            )?;
            Ok(ResultData::Mutation(MutationResult {
                operation: MutationKind::NodeRemove,
                changed_ids: vec![id],
                removed_edges,
                details: Vec::new(),
                target: None,
                counts: None,
                commit,
                batch: None,
            }))
        }
    }
}

pub(crate) fn execute_edge(
    command: EdgeCommand,
    context: GraphCommandContext<'_>,
) -> AppResult<ResultData> {
    match command {
        EdgeCommand::Add(AddEdgeArgs {
            source_id,
            relation,
            target_id,
            detail,
            valid_from,
            valid_to,
        }) => {
            let source_id = resolve_existing_node_id(context.graph_file, &source_id);
            let target_id = resolve_existing_node_id(context.graph_file, &target_id);
            add_edge(
                context.graph_file,
                Edge {
                    source_id: source_id.clone(),
                    relation: relation.clone(),
                    target_id: target_id.clone(),
                    properties: EdgeProperties {
                        detail,
                        valid_from: valid_from.unwrap_or_default(),
                        valid_to: valid_to.unwrap_or_default(),
                        ..EdgeProperties::default()
                    },
                },
            )?;
            let commit = crate::commit_with_event(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
                "edge.add",
                Some(format!("{source_id} {relation} {target_id}")),
            )?;
            Ok(ResultData::Mutation(MutationResult {
                operation: MutationKind::EdgeAdd,
                changed_ids: vec![source_id, relation, target_id],
                removed_edges: 0,
                details: Vec::new(),
                target: None,
                counts: None,
                commit,
                batch: None,
            }))
        }
        EdgeCommand::AddBatch(AddEdgeBatchArgs { file }) => {
            use std::fs::File;
            use std::io::BufReader;

            let file_handle = File::open(&file)?;
            let mut reader = ReaderBuilder::new()
                .has_headers(true)
                .from_reader(BufReader::new(file_handle));

            let mut added = 0;
            let mut skipped = 0;
            let mut errors = Vec::new();

            for result in reader.records() {
                match result {
                    Ok(record) => {
                        let source_id = record.get(0).unwrap_or("");
                        let relation = record.get(1).unwrap_or("");
                        let target_id = record.get(2).unwrap_or("");
                        let detail = record.get(3).unwrap_or("");

                        if source_id.is_empty() || relation.is_empty() || target_id.is_empty() {
                            errors.push(format!("Invalid row: {:?}", record));
                            skipped += 1;
                            continue;
                        }

                        add_edge(
                            context.graph_file,
                            Edge {
                                source_id: resolve_existing_node_id(context.graph_file, source_id),
                                relation: relation.to_string(),
                                target_id: resolve_existing_node_id(context.graph_file, target_id),
                                properties: EdgeProperties {
                                    detail: detail.to_string(),
                                    ..EdgeProperties::default()
                                },
                            },
                        )?;
                        added += 1;
                    }
                    Err(error) => {
                        errors.push(format!("CSV error: {}", error));
                        skipped += 1;
                    }
                }
            }

            let commit = crate::commit_with_event(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
                "edge.add-batch",
                Some(format!("file={} added={}", file, added)),
            )?;
            Ok(ResultData::Mutation(MutationResult {
                operation: MutationKind::EdgeAddBatch,
                changed_ids: Vec::new(),
                removed_edges: 0,
                details: Vec::new(),
                target: None,
                counts: None,
                commit,
                batch: Some(BatchCounts {
                    added,
                    skipped,
                    errors,
                }),
            }))
        }
        EdgeCommand::Remove(RemoveEdgeArgs {
            source_id,
            relation,
            target_id,
        }) => {
            let source_id = resolve_existing_node_id(context.graph_file, &source_id);
            let target_id = resolve_existing_node_id(context.graph_file, &target_id);
            remove_edge(context.graph_file, &source_id, &relation, &target_id)?;
            let commit = crate::commit_with_event(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
                "edge.remove",
                Some(format!("{source_id} {relation} {target_id}")),
            )?;
            Ok(ResultData::Mutation(MutationResult {
                operation: MutationKind::EdgeRemove,
                changed_ids: vec![source_id, relation, target_id],
                removed_edges: 0,
                details: Vec::new(),
                target: None,
                counts: None,
                commit,
                batch: None,
            }))
        }
    }
}

/// Shared normalized get boundary: an exact stored id wins, otherwise the
/// stored-prefix normalization used by CLI `node get` applies.
pub(crate) fn resolve_existing_node_id(graph: &GraphFile, raw_id: &str) -> String {
    if graph.node_by_id(raw_id).is_some() {
        return raw_id.to_owned();
    }
    crate::validate::normalize_node_id(raw_id)
}

pub(crate) fn parse_match_mode(raw: Option<&str>) -> AppResult<crate::search::MatchMode> {
    use crate::search::MatchMode;
    match raw.unwrap_or("ranked") {
        "ranked" => Ok(MatchMode::Ranked),
        "any" => Ok(MatchMode::Any),
        "all" => Ok(MatchMode::All),
        "phrase" => Ok(MatchMode::Phrase),
        "exact-id" | "exact_id" => Ok(MatchMode::ExactId),
        "agent" => Ok(MatchMode::Agent),
        other => Err(AppError::invalid_argument(format!(
            "invalid --match mode: {other}"
        ))),
    }
}

fn parse_sort_key(raw: Option<&str>) -> AppResult<crate::search::SortKey> {
    use crate::search::SortKey;
    match raw.unwrap_or("score") {
        "score" => Ok(SortKey::Score),
        "importance" => Ok(SortKey::Importance),
        "confidence" => Ok(SortKey::Confidence),
        "created-at" | "created_at" => Ok(SortKey::CreatedAt),
        "connections" => Ok(SortKey::Connections),
        other => Err(AppError::invalid_argument(format!(
            "invalid --sort key: {other}"
        ))),
    }
}

fn parse_explain_level(raw: Option<&str>) -> AppResult<crate::search::ExplainLevel> {
    use crate::search::ExplainLevel;
    match raw {
        None => Ok(ExplainLevel::None),
        Some("summary") => Ok(ExplainLevel::Summary),
        Some("full") => Ok(ExplainLevel::Full),
        Some(other) => Err(AppError::invalid_argument(format!(
            "invalid --explain level: {other}"
        ))),
    }
}

fn validate_search_bounds(options: &crate::search::SearchOptions) -> AppResult<()> {
    if options.limit == 0 {
        return Err(AppError::invalid_argument("--limit must be positive"));
    }
    for (label, value) in [
        ("min-importance", options.filters.min_importance),
        ("min-confidence", options.filters.min_confidence),
    ] {
        if let Some(value) = value
            && (!value.is_finite() || !(0.0..=1.0).contains(&value))
        {
            return Err(AppError::invalid_argument(format!(
                "--{label} must be between 0 and 1"
            )));
        }
    }
    if let Some(valid_at) = &options.filters.valid_at
        && crate::time_util::normalize_validity_timestamp(valid_at).is_none()
    {
        return Err(AppError::invalid_argument(format!(
            "invalid --valid-at: {valid_at}"
        )));
    }
    Ok(())
}

fn render_search_response(response: &crate::search::SearchResponse, json: bool) -> String {
    if json {
        return serde_json::to_string_pretty(response).unwrap_or_else(|_| "{}".to_owned());
    }
    let mut sections = Vec::new();
    for page in &response.pages {
        let mut lines = vec![format!(
            "= find \"{}\" (shown {}/{})",
            page.query, page.returned, page.total
        )];
        for hit in &page.hits {
            lines.push(format!("- {} | score: {}", hit.id, hit.score.unwrap_or(0)));
        }
        sections.push(lines.join("\n"));
    }
    format!("{}\n", sections.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::FindMode as CliFindMode;
    use anyhow::Result;

    struct FindOnlyStore;

    impl GraphStore for FindOnlyStore {
        fn create_graph_path(&self, _graph_name: &str) -> PathBuf {
            PathBuf::from("unused.db")
        }

        fn create_graph(&self, _graph_name: &str) -> Result<PathBuf> {
            anyhow::bail!("store not used by find tests")
        }

        fn resolve_graph_path(&self, _graph: &str) -> Result<PathBuf> {
            anyhow::bail!("store not used by find tests")
        }

        fn list_graphs(&self) -> Result<Vec<(String, PathBuf)>> {
            anyhow::bail!("store not used by find tests")
        }

        fn load_graph(&self, _path: &Path) -> Result<crate::storage::LoadedGraph> {
            anyhow::bail!("store not used by find tests")
        }

        fn save_graph(
            &self,
            _path: &Path,
            _graph: &GraphFile,
        ) -> Result<crate::storage::StorageOutcome> {
            anyhow::bail!("store not used by find tests")
        }
    }

    fn searchable_graph() -> GraphFile {
        let mut graph = GraphFile::new("find-eval");
        for (id, name, description) in [
            ("concept:alpha", "Alpha", "alpha component"),
            ("concept:beta", "Beta", "beta component"),
        ] {
            graph.nodes.push(Node {
                id: id.to_owned(),
                r#type: "Concept".to_owned(),
                name: name.to_owned(),
                properties: NodeProperties {
                    description: description.to_owned(),
                    provenance: "test".to_owned(),
                    ..NodeProperties::default()
                },
                source_files: vec!["docs/test.md".to_owned()],
            });
        }
        graph.refresh_counts();
        graph
    }

    fn run_find(json: bool, full: bool, output_size: Option<usize>) -> String {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("find-eval.json");
        let mut graph = searchable_graph();
        let store = FindOnlyStore;
        let command = NodeCommand::Find {
            queries: vec!["alpha".to_owned(), "beta".to_owned()],
            limit: 5,
            mode: CliFindMode::Fuzzy,
            full,
            output_size,
            json,
            debug_score: false,
            include_metadata: false,
            tune: None,
            vector_query: None,
            match_mode: None,
            exclude: Vec::new(),
            type_filter: Vec::new(),
            domain: None,
            provenance: None,
            min_importance: None,
            min_confidence: None,
            valid_at: None,
            sort: None,
            offset: 0,
            exclude_features: false,
            explain: None,
        };

        crate::output::evaluation_counter::take();
        let data = execute_node(
            command,
            GraphCommandContext {
                graph_name: "find-eval",
                path: &path,
                source_fingerprint: "test-fingerprint",
                user_short_uid: "aaaaaa",
                graph_file: &mut graph,
                schema: None,
                store: &store,
            },
        )
        .expect("find succeeds");
        assert_eq!(
            crate::output::evaluation_counter::take(),
            2,
            "two queries must be evaluated exactly twice"
        );
        let result = crate::app::contract::ApplicationResult::new(
            crate::app::contract::CommandId::Find,
            crate::app::contract::Scope::graph("find-eval"),
            data,
        );
        crate::app::render::render_result(Some(&graph), &result)
    }

    #[test]
    fn find_evaluates_each_query_once_for_json_output() {
        let rendered = run_find(true, false, None);

        assert!(rendered.contains("\"total\": 2"));
        assert_eq!(rendered.matches("\"query\"").count(), 2);
    }

    #[test]
    fn find_evaluates_each_query_once_for_compact_output() {
        let rendered = run_find(false, false, None);

        assert!(rendered.contains("? alpha"));
        assert!(rendered.contains("? beta"));
    }

    #[test]
    fn find_evaluates_each_query_once_for_full_output() {
        let rendered = run_find(false, true, None);

        assert!(rendered.contains("? alpha"));
        assert!(rendered.contains("? beta"));
    }

    #[test]
    fn find_evaluates_each_query_once_with_explicit_output_size() {
        let rendered = run_find(false, false, Some(600));

        assert!(rendered.contains("? alpha"));
        assert!(rendered.contains("? beta"));
    }
}
