//! Hard UTF-8 byte budgets for the typed read tools (`kg_find` / `kg_get`).
//!
//! The budget unit is the compact JSON serialization of the complete MCP
//! tool result: `content`, `structuredContent`, `isError` and metadata,
//! excluding the JSON-RPC envelope. Text and structured data mirror one
//! typed DTO, so both copies count.
//!
//! Packing is deterministic: candidates are visited in rank order, identity
//! (`id`, `name`, `type`, `score`, `origin`, `match_reason`) is never dropped to fit a later
//! candidate, and only display strings (name, description, facts, note
//! bodies) are shortened at UTF-8 scalar boundaries. IDs, scores, counts,
//! enums and source identifiers are whole or absent, never partial.

use rmcp::model::{CallToolResult, Content};
use serde::Serialize;
use serde_json::Value;

use crate::app::contract::{AppError, AppResult, ErrorReason};
use crate::search::{MatchReason, ScoreOrigin};

/// Default complete-result budget for `kg_find`.
pub const DEFAULT_FIND_BUDGET_BYTES: usize = 1200;
/// Default complete-result budget for `kg_get`.
pub const DEFAULT_GET_BUDGET_BYTES: usize = 3000;
/// Smallest accepted explicit budget.
pub const MIN_BUDGET_BYTES: i64 = 512;
/// Largest accepted explicit budget.
pub const MAX_BUDGET_BYTES: i64 = 16384;
/// Bounded display snippet for a description, fact or note body.
pub const MAX_SNIPPET_BYTES: usize = 160;

/// Largest name length used when a full name cannot fit the budget.
const MAX_IDENTITY_NAME_BYTES: usize = 160;
const ELLIPSIS: &str = "…";

/// Resolve an optional `budget_bytes` argument, enforcing the accepted range
/// before any graph work happens.
pub fn resolve_budget(raw: Option<i64>, default: usize) -> AppResult<usize> {
    let Some(value) = raw else {
        return Ok(default);
    };
    if !(MIN_BUDGET_BYTES..=MAX_BUDGET_BYTES).contains(&value) {
        return Err(AppError::invalid_argument(format!(
            "budget_bytes must be between {MIN_BUDGET_BYTES} and {MAX_BUDGET_BYTES}, got {value}"
        )));
    }
    Ok(value as usize)
}

/// One typed result for text and `structuredContent`: both come from the
/// same DTO, and domain errors are tool results with `isError`.
pub fn typed_result<T: Serialize>(dto: &T, is_error: bool) -> CallToolResult {
    let text = serde_json::to_string(dto).unwrap_or_else(|_| "{}".to_owned());
    let structured = serde_json::to_value(dto).unwrap_or(Value::Null);
    CallToolResult {
        content: vec![Content::text(text)],
        structured_content: Some(structured),
        is_error: Some(is_error),
        meta: None,
    }
}

/// Size of the complete serialized tool result, exactly as the server sends
/// it (JSON-RPC framing excluded).
pub fn result_bytes<T: Serialize>(dto: &T, is_error: bool) -> usize {
    serde_json::to_vec(&typed_result(dto, is_error)).map_or(usize::MAX, |bytes| bytes.len())
}

/// Shorten `text` to at most `max_bytes` UTF-8 bytes at a scalar boundary.
/// Returns the shortened text and whether anything was removed.
pub fn truncate_snippet(text: &str, max_bytes: usize) -> (String, bool) {
    debug_assert!(max_bytes >= ELLIPSIS.len());
    if text.len() <= max_bytes {
        return (text.to_owned(), false);
    }
    let keep = max_bytes.saturating_sub(ELLIPSIS.len());
    let mut end = keep.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (format!("{}{ELLIPSIS}", &text[..end]), true)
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
    pub match_reason: Option<MatchReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omitted: Option<OmittedFindDto>,
}

/// Exact counts of stored find fields that the budget left out.
#[derive(Debug, Clone, Default, Serialize)]
pub struct OmittedFindDto {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub facts: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub aliases: usize,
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
    /// True when the budget or the requested detail omitted any data.
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub truncated_fields: Vec<String>,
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

/// Exact counts of stored get fields that the budget left out.
#[derive(Debug, Clone, Default, Serialize)]
pub struct OmittedNodeDto {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub facts: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sources: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub aliases: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub notes: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub relations: usize,
}

/// The node object of a `kg_get` result.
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omitted: Option<OmittedNodeDto>,
}

/// Successful `kg_get` result.
#[derive(Debug, Clone, Serialize)]
pub struct GetResponseDto {
    pub status: &'static str,
    pub graph: String,
    pub node: NodeDto,
    /// True when the budget or compact detail omitted any data.
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub truncated_fields: Vec<String>,
}

/// Typed error body shared by both tools; `graph` is present while it fits.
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
    pub reason: Option<ErrorReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery: Option<crate::app::contract::Recovery>,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

impl OmittedNodeDto {
    fn is_empty(&self) -> bool {
        self.facts == 0
            && self.sources == 0
            && self.aliases == 0
            && self.notes == 0
            && self.relations == 0
    }
}

/// Remove the last element of an included collection, clearing the field
/// when it becomes empty so the JSON does not carry `[]`.
fn pop_last<T>(slot: &mut Option<Vec<T>>) {
    if let Some(list) = slot.as_mut() {
        list.pop();
        if list.is_empty() {
            *slot = None;
        }
    }
}

/// A stored node as seen by `kg_find` packing.
#[derive(Debug, Clone)]
pub struct FindCandidate {
    pub id: String,
    pub name: String,
    pub node_type: String,
    pub score: Option<i64>,
    pub origin: Option<ScoreOrigin>,
    pub match_reason: Option<MatchReason>,
    pub description: String,
    pub facts: Vec<String>,
    pub aliases: Vec<String>,
}

/// Page metadata for one `kg_find` result.
#[derive(Debug)]
pub struct FindPage {
    pub graph: String,
    pub matched_total: usize,
    pub total: usize,
    pub offset: usize,
    pub budget: usize,
    pub full: bool,
}

/// A stored node as seen by `kg_get` packing.
#[derive(Debug, Clone)]
pub struct GetCandidate {
    pub id: String,
    pub name: String,
    pub node_type: String,
    pub description: String,
    pub facts: Vec<String>,
    pub sources: Vec<String>,
    pub aliases: Vec<String>,
    pub domain_area: Option<String>,
    pub provenance: Option<String>,
    pub confidence: Option<f64>,
    pub importance: f64,
    pub created_at: Option<String>,
    pub valid_from: Option<String>,
    pub valid_to: Option<String>,
    pub notes: Vec<NoteDto>,
    pub relations: Vec<RelationDto>,
}

/// Metadata for one `kg_get` result.
#[derive(Debug)]
pub struct GetPage {
    pub graph: String,
    pub budget: usize,
    pub full: bool,
}

fn too_small(budget: usize, subject: &str) -> AppError {
    AppError::invalid_argument(format!(
        "budget_bytes {budget} is too small for {subject}; increase budget_bytes"
    ))
    .with_reason(ErrorReason::ResponseBudgetTooSmall)
}

fn sync_find(dto: &mut FindResponseDto) {
    dto.returned = dto.hits.len();
    dto.next_offset = (dto.returned > 0)
        .then(|| dto.offset.checked_add(dto.returned))
        .flatten()
        .filter(|next| *next < dto.total);
}

/// Pack ranked find candidates into one budgeted response.
///
/// Identity is admitted first for every candidate that fits, then direct
/// evidence in the same rank order. The first mandatory identity must fit;
/// a later candidate that does not fit ends the page.
pub fn pack_find(
    page: FindPage,
    candidates: Vec<FindCandidate>,
) -> Result<FindResponseDto, AppError> {
    let budget = page.budget;
    let mut dto = FindResponseDto {
        status: "ok",
        graph: page.graph,
        matched_total: page.matched_total,
        total: page.total,
        returned: 0,
        offset: page.offset,
        hits: Vec::new(),
        truncated: false,
        truncated_fields: Vec::new(),
        next_offset: None,
    };
    let fits = |dto: &FindResponseDto| result_bytes(dto, false) <= budget;

    let mut identity_omitted = false;
    for candidate in &candidates {
        dto.hits.push(FindHitDto {
            id: candidate.id.clone(),
            name: candidate.name.clone(),
            node_type: candidate.node_type.clone(),
            score: candidate.score,
            origin: candidate.origin,
            match_reason: candidate.match_reason,
            description: None,
            facts: None,
            aliases: None,
            omitted: None,
        });
        sync_find(&mut dto);
        if fits(&dto) {
            continue;
        }

        let index = dto.hits.len() - 1;
        let (short, cut) = truncate_snippet(&candidate.name, MAX_IDENTITY_NAME_BYTES);
        if cut {
            dto.hits[index].name = short;
            if fits(&dto) {
                dto.truncated_fields.push(format!("hits[{index}].name"));
                continue;
            }
        }
        dto.hits.pop();
        sync_find(&mut dto);
        if dto.hits.is_empty() {
            return Err(too_small(budget, "the first hit identity"));
        }
        // Never skip an earlier hit to fit a later one.
        identity_omitted = true;
        break;
    }

    let included = dto.hits.len();
    let mut evidence_omitted = false;
    for (index, candidate) in candidates.iter().take(included).enumerate() {
        if !candidate.description.is_empty() {
            let (snippet, cut) = truncate_snippet(&candidate.description, MAX_SNIPPET_BYTES);
            dto.hits[index].description = Some(snippet);
            if fits(&dto) {
                if cut {
                    dto.truncated_fields
                        .push(format!("hits[{index}].description"));
                }
            } else {
                dto.hits[index].description = None;
                evidence_omitted = true;
            }
        }

        if !page.full {
            continue;
        }

        let mut omitted = OmittedFindDto::default();
        let mut added = 0;
        for (fact_index, fact) in candidate.facts.iter().enumerate() {
            let (snippet, cut) = truncate_snippet(fact, MAX_SNIPPET_BYTES);
            dto.hits[index]
                .facts
                .get_or_insert_with(Vec::new)
                .push(snippet);
            if fits(&dto) {
                if cut {
                    dto.truncated_fields
                        .push(format!("hits[{index}].facts[{fact_index}]"));
                }
                added += 1;
            } else {
                pop_last(&mut dto.hits[index].facts);
                omitted.facts = candidate.facts.len() - added;
                break;
            }
        }

        let mut added = 0;
        for alias in &candidate.aliases {
            dto.hits[index]
                .aliases
                .get_or_insert_with(Vec::new)
                .push(alias.clone());
            if fits(&dto) {
                added += 1;
            } else {
                pop_last(&mut dto.hits[index].aliases);
                omitted.aliases = candidate.aliases.len() - added;
                break;
            }
        }

        if omitted.facts > 0 || omitted.aliases > 0 {
            evidence_omitted = true;
            dto.hits[index].omitted = Some(omitted);
        }
    }

    sync_find(&mut dto);
    dto.truncated = dto.next_offset.is_some()
        || identity_omitted
        || evidence_omitted
        || !dto.truncated_fields.is_empty();
    // Metadata (omission counts, truncation paths) is added after the
    // incremental checks; drop the lowest-priority evidence until the
    // complete result fits again.
    while result_bytes(&dto, false) > budget {
        trim_find_once(&mut dto, budget)?;
        dto.truncated = true;
    }
    Ok(dto)
}

fn trim_find_once(dto: &mut FindResponseDto, budget: usize) -> Result<(), AppError> {
    for index in (0..dto.hits.len()).rev() {
        if dto.hits[index]
            .aliases
            .as_ref()
            .is_some_and(|list| !list.is_empty())
        {
            pop_last(&mut dto.hits[index].aliases);
            dto.hits[index]
                .omitted
                .get_or_insert_with(OmittedFindDto::default)
                .aliases += 1;
            return Ok(());
        }
        if dto.hits[index]
            .facts
            .as_ref()
            .is_some_and(|list| !list.is_empty())
        {
            let fact_index = dto.hits[index].facts.as_ref().map_or(0, Vec::len) - 1;
            pop_last(&mut dto.hits[index].facts);
            dto.hits[index]
                .omitted
                .get_or_insert_with(OmittedFindDto::default)
                .facts += 1;
            let path = format!("hits[{index}].facts[{fact_index}]");
            dto.truncated_fields.retain(|entry| entry != &path);
            return Ok(());
        }
        if dto.hits[index].description.take().is_some() {
            let path = format!("hits[{index}].description");
            dto.truncated_fields.retain(|entry| entry != &path);
            return Ok(());
        }
    }
    if dto.hits.len() > 1 {
        let index = dto.hits.len() - 1;
        let prefix = format!("hits[{index}].");
        dto.hits.pop();
        dto.truncated_fields
            .retain(|entry| !entry.starts_with(&prefix));
        sync_find(dto);
        return Ok(());
    }
    if !dto.truncated_fields.is_empty() {
        dto.truncated_fields.pop();
        return Ok(());
    }
    Err(too_small(budget, "the first hit identity"))
}

/// Pack one get candidate into a budgeted response. The node identity must
/// fit; compact keeps two facts and one source, full adds the remaining
/// stored fields in a stable order.
pub fn pack_get(page: GetPage, candidate: GetCandidate) -> Result<GetResponseDto, AppError> {
    let budget = page.budget;
    let mut dto = GetResponseDto {
        status: "ok",
        graph: page.graph,
        node: NodeDto {
            id: candidate.id.clone(),
            name: candidate.name.clone(),
            node_type: candidate.node_type.clone(),
            description: None,
            facts: None,
            sources: None,
            aliases: None,
            domain_area: None,
            provenance: None,
            confidence: None,
            importance: None,
            created_at: None,
            valid_from: None,
            valid_to: None,
            notes: None,
            relations: None,
            omitted: None,
        },
        truncated: false,
        truncated_fields: Vec::new(),
    };
    let fits = |dto: &GetResponseDto| result_bytes(dto, false) <= budget;

    if !fits(&dto) {
        let (short, cut) = truncate_snippet(&candidate.name, MAX_IDENTITY_NAME_BYTES);
        if cut {
            dto.node.name = short;
            if fits(&dto) {
                dto.truncated_fields.push("node.name".to_owned());
            }
        }
    }
    if !fits(&dto) {
        return Err(too_small(budget, "the requested node identity"));
    }

    let mut evidence_omitted = false;
    if !candidate.description.is_empty() {
        let (snippet, cut) = truncate_snippet(&candidate.description, MAX_SNIPPET_BYTES);
        dto.node.description = Some(snippet);
        if fits(&dto) {
            if cut {
                dto.truncated_fields.push("node.description".to_owned());
            }
        } else {
            dto.node.description = None;
            evidence_omitted = true;
        }
    }

    let max_facts = if page.full { usize::MAX } else { 2 };
    let max_sources = if page.full { usize::MAX } else { 1 };
    let mut omitted = OmittedNodeDto::default();

    let mut added = 0;
    for (fact_index, fact) in candidate.facts.iter().enumerate() {
        if added == max_facts {
            omitted.facts = candidate.facts.len() - added;
            break;
        }
        let (snippet, cut) = truncate_snippet(fact, MAX_SNIPPET_BYTES);
        dto.node.facts.get_or_insert_with(Vec::new).push(snippet);
        if fits(&dto) {
            if cut {
                dto.truncated_fields
                    .push(format!("node.facts[{fact_index}]"));
            }
            added += 1;
        } else {
            pop_last(&mut dto.node.facts);
            omitted.facts = candidate.facts.len() - added;
            break;
        }
    }

    let mut added = 0;
    for source in &candidate.sources {
        if added == max_sources {
            omitted.sources = candidate.sources.len() - added;
            break;
        }
        // Source identifiers are provenance: whole or absent, never partial.
        dto.node
            .sources
            .get_or_insert_with(Vec::new)
            .push(source.clone());
        if fits(&dto) {
            added += 1;
        } else {
            pop_last(&mut dto.node.sources);
            omitted.sources = candidate.sources.len() - added;
            break;
        }
    }

    if page.full {
        let mut added = 0;
        for alias in &candidate.aliases {
            dto.node
                .aliases
                .get_or_insert_with(Vec::new)
                .push(alias.clone());
            if fits(&dto) {
                added += 1;
            } else {
                pop_last(&mut dto.node.aliases);
                omitted.aliases = candidate.aliases.len() - added;
                break;
            }
        }

        if let Some(domain_area) = &candidate.domain_area {
            let (snippet, cut) = truncate_snippet(domain_area, MAX_SNIPPET_BYTES);
            dto.node.domain_area = Some(snippet);
            if fits(&dto) {
                if cut {
                    dto.truncated_fields.push("node.domain_area".to_owned());
                }
            } else {
                dto.node.domain_area = None;
                evidence_omitted = true;
            }
        }
        if let Some(provenance) = &candidate.provenance {
            let (snippet, cut) = truncate_snippet(provenance, MAX_SNIPPET_BYTES);
            dto.node.provenance = Some(snippet);
            if fits(&dto) {
                if cut {
                    dto.truncated_fields.push("node.provenance".to_owned());
                }
            } else {
                dto.node.provenance = None;
                evidence_omitted = true;
            }
        }
        if let Some(value) = candidate.created_at {
            dto.node.created_at = Some(value);
            if !fits(&dto) {
                dto.node.created_at = None;
                evidence_omitted = true;
            }
        }
        if let Some(value) = candidate.valid_from {
            dto.node.valid_from = Some(value);
            if !fits(&dto) {
                dto.node.valid_from = None;
                evidence_omitted = true;
            }
        }
        if let Some(value) = candidate.valid_to {
            dto.node.valid_to = Some(value);
            if !fits(&dto) {
                dto.node.valid_to = None;
                evidence_omitted = true;
            }
        }
        dto.node.confidence = candidate.confidence;
        if !fits(&dto) {
            dto.node.confidence = None;
            evidence_omitted = true;
        }
        dto.node.importance = Some(candidate.importance);
        if !fits(&dto) {
            dto.node.importance = None;
            evidence_omitted = true;
        }

        let mut added = 0;
        for (note_index, note) in candidate.notes.iter().enumerate() {
            let (body, cut) = truncate_snippet(&note.body, MAX_SNIPPET_BYTES);
            dto.node.notes.get_or_insert_with(Vec::new).push(NoteDto {
                id: note.id.clone(),
                body,
                tags: note.tags.clone(),
                author: note.author.clone(),
                created_at: note.created_at.clone(),
            });
            if fits(&dto) {
                if cut {
                    dto.truncated_fields
                        .push(format!("node.notes[{note_index}].body"));
                }
                added += 1;
            } else {
                pop_last(&mut dto.node.notes);
                omitted.notes = candidate.notes.len() - added;
                break;
            }
        }

        let mut added = 0;
        for relation in &candidate.relations {
            dto.node
                .relations
                .get_or_insert_with(Vec::new)
                .push(relation.clone());
            if fits(&dto) {
                added += 1;
            } else {
                pop_last(&mut dto.node.relations);
                omitted.relations = candidate.relations.len() - added;
                break;
            }
        }
    }

    dto.truncated = evidence_omitted || !dto.truncated_fields.is_empty();
    if !omitted.is_empty() {
        dto.node.omitted = Some(omitted.clone());
        dto.truncated = true;
    }
    // Metadata (omission counts, truncation paths) is added after the
    // incremental checks; drop the lowest-priority evidence until the
    // complete result fits again.
    while result_bytes(&dto, false) > budget {
        trim_get_once(&mut dto, &mut omitted, budget)?;
        dto.truncated = true;
    }
    dto.node.omitted = (!omitted.is_empty()).then_some(omitted);
    Ok(dto)
}

/// Drop one optional metadata field, most expendable first. The short-circuit
/// chain keeps the choice deterministic while trimming.
fn drop_optional_metadata(node: &mut NodeDto) -> bool {
    node.valid_to.take().is_some()
        || node.valid_from.take().is_some()
        || node.created_at.take().is_some()
        || node.confidence.take().is_some()
        || node.provenance.take().is_some()
        || node.domain_area.take().is_some()
        || node.importance.take().is_some()
}

fn trim_get_once(
    dto: &mut GetResponseDto,
    omitted: &mut OmittedNodeDto,
    budget: usize,
) -> Result<(), AppError> {
    if let Some(relations) = dto.node.relations.as_mut().filter(|list| !list.is_empty()) {
        relations.pop();
        omitted.relations += 1;
    } else if let Some(notes) = dto.node.notes.as_mut().filter(|list| !list.is_empty()) {
        let note_index = notes.len() - 1;
        notes.pop();
        omitted.notes += 1;
        let path = format!("node.notes[{note_index}].body");
        dto.truncated_fields.retain(|entry| entry != &path);
    } else if let Some(aliases) = dto.node.aliases.as_mut().filter(|list| !list.is_empty()) {
        aliases.pop();
        omitted.aliases += 1;
    } else if let Some(facts) = dto.node.facts.as_mut().filter(|list| !list.is_empty()) {
        let fact_index = facts.len() - 1;
        facts.pop();
        omitted.facts += 1;
        let path = format!("node.facts[{fact_index}]");
        dto.truncated_fields.retain(|entry| entry != &path);
    } else if let Some(sources) = dto.node.sources.as_mut().filter(|list| !list.is_empty()) {
        sources.pop();
        omitted.sources += 1;
    } else if drop_optional_metadata(&mut dto.node) {
    } else if dto.node.description.take().is_some() {
        dto.truncated_fields
            .retain(|entry| entry != "node.description");
    } else if dto.node.name.len() > 32 {
        // A shortened identity is already marked; keep it as the last
        // resort before dropping optional truncation metadata.
        let (short, _) = truncate_snippet(&dto.node.name, dto.node.name.len() / 2);
        dto.node.name = short;
    } else if !dto.truncated_fields.is_empty() {
        dto.truncated_fields.pop();
    } else {
        return Err(too_small(budget, "the requested node identity"));
    }
    dto.node.omitted = (!omitted.is_empty()).then_some(omitted.clone());
    Ok(())
}

/// Build a bounded typed error result. Optional graph context, recovery and
/// message detail are dropped in that order until the result fits; the
/// minimal fallback fits the smallest accepted budget.
pub fn error_result(error: AppError, graph: Option<String>, budget: usize) -> CallToolResult {
    let mut dto = ErrorResponseDto {
        status: "error",
        graph,
        error: ErrorBodyDto {
            code: error.category.as_str().to_owned(),
            message: error.message,
            reason: error.reason,
            recovery: error.recovery.map(|recovery| *recovery),
        },
    };
    let fits = |dto: &ErrorResponseDto| result_bytes(dto, true) <= budget;

    if !fits(&dto) {
        dto.error.recovery = None;
    }
    if !fits(&dto) {
        dto.graph = None;
    }
    for _ in 0..24 {
        if fits(&dto) || dto.error.message.len() <= 8 {
            break;
        }
        let keep = (dto.error.message.len() * 3 / 4).max(4);
        dto.error.message = truncate_snippet(&dto.error.message, keep).0;
    }
    if !fits(&dto) {
        dto.error.message.clear();
    }
    if !fits(&dto) {
        dto.error.reason = None;
    }
    if !fits(&dto) {
        dto.error.message = "error".to_owned();
    }

    let result = typed_result(&dto, true);
    debug_assert!(
        serde_json::to_vec(&result).map_or(true, |bytes| bytes.len() <= budget),
        "minimal typed error exceeds the accepted minimum budget"
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::contract::RecoveryAction;

    fn candidate(id: &str, name: &str, description: &str, facts: Vec<String>) -> FindCandidate {
        FindCandidate {
            id: id.to_owned(),
            name: name.to_owned(),
            node_type: "Concept".to_owned(),
            score: Some(42),
            origin: Some(ScoreOrigin::Lexical),
            match_reason: None,
            description: description.to_owned(),
            facts,
            aliases: Vec::new(),
        }
    }

    fn page(budget: usize, full: bool) -> FindPage {
        FindPage {
            graph: "g".to_owned(),
            matched_total: 2,
            total: 2,
            offset: 0,
            budget,
            full,
        }
    }

    #[test]
    fn budget_resolution_enforces_range() {
        assert_eq!(resolve_budget(None, 1200).unwrap(), 1200);
        assert_eq!(resolve_budget(Some(512), 1200).unwrap(), 512);
        assert_eq!(resolve_budget(Some(16384), 1200).unwrap(), 16384);
        for invalid in [511, 16385, 0, -1] {
            assert_eq!(
                resolve_budget(Some(invalid), 1200)
                    .unwrap_err()
                    .category
                    .as_str(),
                "invalid_argument"
            );
        }
    }

    #[test]
    fn snippet_truncation_is_utf8_safe_and_bounded() {
        let (text, cut) = truncate_snippet("short", 160);
        assert_eq!(text, "short");
        assert!(!cut);

        let long = "é".repeat(200);
        let (text, cut) = truncate_snippet(&long, 160);
        assert!(cut);
        assert!(text.len() <= 160, "{} bytes", text.len());
        assert!(text.is_char_boundary(text.len()));
        assert!(text.ends_with('…'));

        let emoji = "🚀".repeat(100);
        let (text, cut) = truncate_snippet(&emoji, 159);
        assert!(cut);
        assert!(text.len() <= 159);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn minimal_errors_fit_the_smallest_budget() {
        for error in [
            AppError::graph_required("graph is required: ".to_owned() + &"x".repeat(4000)),
            AppError::invalid_argument("y".repeat(8000)),
            AppError::node_not_found(format!("node not found: concept:{}", "z".repeat(4000))),
        ] {
            let result = error_result(error, Some("a-graph".to_owned()), 512);
            let bytes = serde_json::to_vec(&result).expect("error result").len();
            assert!(bytes <= 512, "{bytes} bytes");
            assert_eq!(result.is_error, Some(true));
            let structured = result.structured_content.expect("structured error");
            assert_eq!(structured["status"], "error");
            assert!(
                structured["error"]["code"]
                    .as_str()
                    .is_some_and(|code| !code.is_empty())
            );
        }

        // Recovery guidance is optional context: a huge message keeps the
        // coded error but drops the recovery block to fit.
        let error = AppError::graph_required("x".repeat(400)).with_recovery(
            crate::app::contract::Recovery::new(RecoveryAction::SelectGraph),
        );
        let result = error_result(error, None, 512);
        let structured = result.structured_content.expect("structured error");
        assert!(structured["error"]["recovery"].is_null());
    }

    #[test]
    fn first_identity_that_cannot_fit_is_a_coded_error() {
        let candidate = candidate(
            &format!("concept:{}", "x".repeat(400)),
            "Huge",
            "description",
            Vec::new(),
        );
        let error = pack_find(page(512, false), vec![candidate]).unwrap_err();
        assert_eq!(error.reason, Some(ErrorReason::ResponseBudgetTooSmall));
        assert_eq!(error.category.as_str(), "invalid_argument");
    }

    #[test]
    fn ranked_prefix_is_never_skipped_for_a_later_hit() {
        let description = "d".repeat(120);
        let candidates: Vec<FindCandidate> = (0..3)
            .map(|index| {
                candidate(
                    &format!("concept:hit_{index}"),
                    &format!("Hit {index}"),
                    &description,
                    Vec::new(),
                )
            })
            .collect();
        let dto = pack_find(page(700, false), candidates).expect("packed");
        assert!(!dto.hits.is_empty());
        assert!(dto.hits.len() < 3, "budget must force a prefix");
        for (index, hit) in dto.hits.iter().enumerate() {
            assert_eq!(hit.id, format!("concept:hit_{index}"));
        }
        assert_eq!(dto.returned, dto.hits.len());
        assert_eq!(
            dto.next_offset,
            (dto.hits.len() < dto.total).then_some(dto.hits.len())
        );
        assert!(dto.truncated);
    }

    #[test]
    fn match_reason_is_identity_and_counts_toward_budget() {
        let mut with_reason = candidate("concept:zebra", "Zebra", "description", Vec::new());
        with_reason.match_reason = Some(MatchReason::DirectAll);
        let without_reason = candidate("concept:zebra", "Zebra", "description", Vec::new());

        // Identity (incl. match_reason) survives even a tight budget.
        let dto = pack_find(page(700, false), vec![with_reason.clone()]).expect("packed");
        assert_eq!(dto.hits[0].match_reason, Some(MatchReason::DirectAll));
        let structured = serde_json::to_value(&dto).expect("structured");
        assert_eq!(structured["hits"][0]["match_reason"], "direct_all");

        // The reason is whole-enum identity bytes: it counts toward the
        // budget exactly like other identity fields, never partial text.
        let dto_with = pack_find(page(16_384, false), vec![with_reason]).expect("packed");
        let dto_without = pack_find(page(16_384, false), vec![without_reason]).expect("packed");
        assert!(
            result_bytes(&dto_with, false) > result_bytes(&dto_without, false),
            "match_reason must count toward the result budget"
        );
        assert_eq!(dto_without.hits[0].match_reason, None);
        let structured = serde_json::to_value(&dto_without).expect("structured");
        assert!(structured["hits"][0].get("match_reason").is_none());
    }

    #[test]
    fn complete_result_stays_within_budget_with_full_detail() {
        let candidates: Vec<FindCandidate> = (0..5)
            .map(|index| {
                let mut candidate = candidate(
                    &format!("concept:hit_{index}"),
                    &format!("Hit {index}"),
                    &"description ".repeat(40),
                    (0..4).map(|_| "fact data ".repeat(20)).collect(),
                );
                candidate.aliases = vec!["alias".to_owned()];
                candidate
            })
            .collect();
        let dto = pack_find(page(1200, true), candidates).expect("packed");
        assert!(result_bytes(&dto, false) <= 1200);
        assert_eq!(dto.returned, dto.hits.len());
        assert!(dto.truncated);
    }
}
