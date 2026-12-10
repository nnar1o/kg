//! Shared lexical search contract (sprint 9B).
//!
//! This module is the one ranked/ANY/ALL/PHRASE/EXACT-ID search interface used
//! by the CLI, MCP and (later) TUI. It reuses the existing scorer for ranked
//! results and the existing normalizer for term keys; it never runs a second
//! ranker or mutates the primary graph.

pub mod explain;
pub mod filters;
pub mod session;
pub mod terms;

use std::path::PathBuf;

use serde::Serialize;

pub use explain::{
    Bm25Trace, ByteRange, Evidence, EvidenceKind, EvidenceScope, FieldKind, FieldRef, FieldWeights,
    FuzzyTrace, HitExplanation, HybridTrace, ModeTrace, WeightConfig,
};
pub use filters::{compare_sort, filter_node, page_bounds};
pub use session::{SearchSession, SnapshotView};
pub use terms::{
    canonical_groups, direct_eligible, meaningful_groups, name_or_alias_equals, normalize_atom,
    normalized_seq, tokenize_atoms,
};

/// Explicit lexical match mode. `Ranked` keeps the legacy behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum MatchMode {
    #[default]
    Ranked,
    Any,
    All,
    Phrase,
    ExactId,
    /// Deterministic high-precision profile for agents (sprint-016):
    /// exact canonical ID, else exact whole name/alias tier, then direct ALL.
    Agent,
}

impl MatchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ranked => "ranked",
            Self::Any => "any",
            Self::All => "all",
            Self::Phrase => "phrase",
            Self::ExactId => "exact-id",
            Self::Agent => "agent",
        }
    }
}

/// Deterministic sort key for eligible rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SortKey {
    #[default]
    Score,
    Importance,
    Confidence,
    CreatedAt,
    Connections,
}

/// How much score diagnostics to attach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExplainLevel {
    None,
    Summary,
    Full,
}

/// Where the retained score came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreOrigin {
    Lexical,
    RuleOnly,
    ExactId,
}

/// Why an Agent-profile hit qualified. Only set in Agent mode; other modes
/// leave it unset so their wire shape is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchReason {
    ExactId,
    ExactNameOrAlias,
    DirectAll,
}

/// Metadata and validity filters applied after normalization.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SearchFilters {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_importance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_confidence: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_at: Option<String>,
}

/// One search request's options.
#[derive(Debug, Clone, Serialize)]
pub struct SearchOptions {
    #[serde(skip)]
    pub mode: crate::output::FindMode,
    #[serde(skip)]
    pub tune: Option<crate::output::FindTune>,
    #[serde(skip)]
    pub explicit_vector_weight: bool,
    pub match_mode: MatchMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
    #[serde(flatten)]
    pub filters: SearchFilters,
    pub sort: SortKey,
    pub limit: usize,
    pub include_features: bool,
    pub include_metadata: bool,
    pub explain: ExplainLevel,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            mode: crate::output::FindMode::Hybrid,
            tune: None,
            explicit_vector_weight: false,
            match_mode: MatchMode::Ranked,
            exclude: Vec::new(),
            filters: SearchFilters::default(),
            sort: SortKey::Score,
            limit: 5,
            include_features: false,
            include_metadata: false,
            explain: ExplainLevel::None,
        }
    }
}

/// One query plus its page offset.
#[derive(Debug, Clone)]
pub struct QuerySpec {
    pub text: String,
    pub offset: usize,
}

/// A full search request.
#[derive(Debug, Clone)]
pub struct SearchRequest {
    pub queries: Vec<QuerySpec>,
    pub options: SearchOptions,
}

/// Immutable snapshot identity used for pages and explanations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotId {
    pub canonical_path: PathBuf,
    pub source_fingerprint: String,
    pub build_fingerprint: String,
}

/// One canonical term group (synonyms collapse into one group).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TermGroup {
    pub key: String,
    pub originals: Vec<String>,
}

/// Direct/neighbor coverage of the query groups.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Coverage {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matched_group_indices: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub neighbor_group_indices: Vec<usize>,
    #[serde(default)]
    pub total_groups: usize,
}

/// One coded warning (bounded validity, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchWarning {
    pub code: String,
    pub message: String,
}

/// Optional summary diagnostics for a returned hit.
#[derive(Debug, Clone, Serialize)]
pub struct ScoreSummary {
    pub origin: ScoreOrigin,
    pub breakdown: crate::output::ScoreBreakdownResult,
    pub coverage: Coverage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<ModeTrace>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExplanationStatus {
    NotRequested,
    Available,
    OmittedByBudget,
    NotApplicable,
}

/// One returned hit: compact identity plus optional diagnostics.
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<ScoreOrigin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub match_reason: Option<MatchReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<ScoreSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<HitExplanation>,
    pub explanation_status: ExplanationStatus,
}

/// One query's page.
#[derive(Debug, Clone, Serialize)]
pub struct SearchPage {
    pub query: String,
    pub matched_total: usize,
    pub total: usize,
    pub returned: usize,
    pub offset: usize,
    pub hits: Vec<SearchHit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<TermGroup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weights: Option<WeightConfig>,
}

/// A search response: snapshot identity, pages and warnings.
#[derive(Debug, Clone, Serialize)]
pub struct SearchResponse {
    pub snapshot: SnapshotId,
    pub pages: Vec<SearchPage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<SearchWarning>,
}
