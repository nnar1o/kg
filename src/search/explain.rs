//! Bounded score diagnostics: mode traces, coverage and selected-hit evidence.
//!
//! Traces are derived from the actual evaluation; nothing here re-ranks or
//! fabricates lexical components. Rule-only and exact-id hits expose a
//! `Rule { reason }` trace instead of fake algorithm values.

use serde::Serialize;

use super::ScoreOrigin;

/// Field categories for evidence and approximate field refs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Id,
    Name,
    Alias,
    Description,
    Fact,
    NoteBody,
    NoteTag,
}

/// A concrete field location.
#[derive(Debug, Clone, Serialize)]
pub struct FieldRef {
    pub field: FieldKind,
    pub node_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FuzzyTrace {
    pub id: u32,
    pub name: u32,
    pub aliases: u32,
    pub description: u32,
    pub facts_after_volume: u32,
    pub notes: u32,
    pub neighbor_after_cap_and_divisor: u32,
    pub primary_hits: u32,
    pub no_primary_divisor: u32,
    pub raw_total: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winning_neighbor_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approximate_fields: Vec<FieldRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bm25Trace {
    pub self_score: f64,
    pub best_neighbor_score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winning_neighbor_id: Option<String>,
    pub fact_volume_factor: f64,
    pub lexical_boost: i64,
    pub proximity_boost: i64,
    pub raw_total: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HybridTrace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fuzzy: Option<FuzzyTrace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bm25: Option<Bm25Trace>,
    pub normalized_fuzzy: f64,
    pub normalized_bm25: f64,
    pub effective_fuzzy_weight: f64,
    pub effective_bm25_weight: f64,
    pub combined_raw: f64,
}

/// Measured mode trace, tagged by `kind`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModeTrace {
    Fuzzy(FuzzyTrace),
    Bm25(Bm25Trace),
    Hybrid(HybridTrace),
    Rule { reason: ScoreOrigin },
}

/// Baseline field weights for one engine.
#[derive(Debug, Clone, Serialize)]
pub struct FieldWeights {
    pub id: u32,
    pub name: u32,
    pub alias: u32,
    pub description: u32,
    pub fact: u32,
    pub note_body: u32,
    pub note_tag: u32,
}

/// Configured/effective weights and field tables (omitted when not applicable).
#[derive(Debug, Clone, Serialize)]
pub struct WeightConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configured_bm25: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configured_fuzzy: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_bm25: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_fuzzy: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bm25_fields: Option<FieldWeights>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fuzzy_fields: Option<FieldWeights>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Literal,
    Normalized,
    Approximate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceScope {
    Direct,
    Neighbor,
}

/// Half-open UTF-8 byte range relative to an excerpt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

/// One piece of selected-hit evidence.
#[derive(Debug, Clone, Serialize)]
pub struct Evidence {
    pub kind: EvidenceKind,
    pub scope: EvidenceScope,
    pub field: FieldKind,
    pub node_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_indices: Vec<usize>,
    pub excerpt: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<ByteRange>,
}

/// Bounded detailed explanation for one selected hit.
#[derive(Debug, Clone, Default, Serialize)]
pub struct HitExplanation {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
    #[serde(default)]
    pub omitted_count: usize,
}

impl WeightConfig {
    /// Baseline field weights from the engine constants.
    pub fn baseline() -> Self {
        let fuzzy = FieldWeights {
            id: 5,
            name: 4,
            alias: 4,
            description: 2,
            fact: 2,
            note_body: 1,
            note_tag: 2,
        };
        let bm25 = FieldWeights {
            id: 5,
            name: 4,
            alias: 4,
            description: 2,
            fact: 2,
            note_body: 1,
            note_tag: 1,
        };
        Self {
            configured_bm25: None,
            configured_fuzzy: None,
            effective_bm25: None,
            effective_fuzzy: None,
            bm25_fields: Some(bm25),
            fuzzy_fields: Some(fuzzy),
        }
    }
}
