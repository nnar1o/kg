//! Shared application contract between the CLI and MCP front ends.
//!
//! Execution produces a typed [`ApplicationResult`]; rendering is a separate
//! adapter (`app::render`). Errors carry a stable [`ErrorCategory`] so MCP can
//! report a machine-readable code without classifying rendered text.

use std::fmt;

use serde::{Serialize, Serializer};

use crate::graph::Node;
use crate::output::FindEvaluation;
use crate::validate::ValidationReport;

/// Stable, machine-readable execution error categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCategory {
    InvalidArgument,
    GraphRequired,
    NotFound,
    Validation,
    Conflict,
    Io,
    Internal,
    /// A mutation reached primary commit but durability could not be confirmed.
    DurabilityUncertain,
}

impl ErrorCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArgument => "invalid_argument",
            Self::GraphRequired => "graph_required",
            Self::NotFound => "not_found",
            Self::Validation => "validation",
            Self::Conflict => "conflict",
            Self::Io => "io",
            Self::Internal => "internal",
            Self::DurabilityUncertain => "durability_uncertain",
        }
    }
}

impl Serialize for ErrorCategory {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

/// Machine-readable subdivision of an [`ErrorCategory`], set at the
/// originating error boundary (never derived from rendered text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorReason {
    InvalidSyntax,
    MissingField,
    InvalidValue,
    UnsupportedCommand,
    GraphNotFound,
    NodeNotFound,
    GraphRequired,
    DuplicateId,
    DurabilityUncertain,
    /// The requested response budget cannot fit the mandatory result identity.
    ResponseBudgetTooSmall,
}

impl ErrorReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidSyntax => "invalid_syntax",
            Self::MissingField => "missing_field",
            Self::InvalidValue => "invalid_value",
            Self::UnsupportedCommand => "unsupported_command",
            Self::GraphNotFound => "graph_not_found",
            Self::NodeNotFound => "node_not_found",
            Self::GraphRequired => "graph_required",
            Self::DuplicateId => "duplicate_id",
            Self::DurabilityUncertain => "durability_uncertain",
            Self::ResponseBudgetTooSmall => "response_budget_too_small",
        }
    }
}

impl Serialize for ErrorReason {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

/// The single corrective action suggested for an error. Recovery never
/// executes a replacement command and never blindly retries a mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryAction {
    CorrectArguments,
    SelectGraph,
    CheckExistingNode,
    InspectCommit,
    ContinueWithoutKg,
    InspectFailure,
}

impl RecoveryAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CorrectArguments => "correct_arguments",
            Self::SelectGraph => "select_graph",
            Self::CheckExistingNode => "check_existing_node",
            Self::InspectCommit => "inspect_commit",
            Self::ContinueWithoutKg => "continue_without_kg",
            Self::InspectFailure => "inspect_failure",
        }
    }
}

impl Serialize for RecoveryAction {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

/// Bounded recovery guidance attached to a typed error.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recovery {
    pub action: RecoveryAction,
    /// One minimal valid current tool call, only when appropriate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<serde_json::Value>,
    /// Existing graph names offered as hints; never a chosen graph.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graphs: Vec<String>,
    /// Total number of selectable graphs discovery found, when known. Kept
    /// separate from `graphs` so a bounded hint list never looks complete
    /// when it was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_total: Option<usize>,
    /// How many selectable graphs are not named in `graphs` because of the
    /// hint bounds. `Some(0)` means every available graph is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitted: Option<usize>,
    /// True when discovery itself failed: counts are unknown and no names
    /// are invented.
    #[serde(default, skip_serializing_if = "is_false")]
    pub discovery_unavailable: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Recovery {
    /// Upper bound for the serialized recovery object (UTF-8 bytes).
    pub const MAX_BYTES: usize = 512;
    /// Upper bound for graph hints.
    pub const MAX_GRAPHS: usize = 5;
    /// Upper bound for the serialized graph-hints array (UTF-8 bytes).
    /// Names are dropped whole, never truncated, to stay within it.
    pub const MAX_GRAPH_BYTES: usize = 256;

    pub fn new(action: RecoveryAction) -> Self {
        Self {
            action,
            example: None,
            graphs: Vec::new(),
            available_total: None,
            omitted: None,
            discovery_unavailable: false,
        }
    }

    pub fn with_example(mut self, example: serde_json::Value) -> Self {
        self.example = Some(example);
        self.sanitized()
    }

    /// Attach hints from the full set of selectable graph `names`. The
    /// total is recorded before bounding so `omitted` always reports how
    /// many available graphs the bounds hid.
    pub fn with_graphs(mut self, mut graphs: Vec<String>) -> Self {
        graphs.sort();
        graphs.dedup();
        self.available_total = Some(graphs.len());
        self.graphs = graphs;
        self.sanitized()
    }

    /// Mark discovery as failed: no names and no counts are invented.
    pub fn with_discovery_unavailable(mut self) -> Self {
        self.graphs.clear();
        self.available_total = None;
        self.omitted = None;
        self.discovery_unavailable = true;
        self
    }

    fn graphs_byte_len(&self) -> usize {
        serde_json::to_string(&self.graphs).map_or(usize::MAX, |text| text.len())
    }

    fn sync_omitted(&mut self) {
        if let Some(total) = self.available_total {
            self.omitted = Some(total.saturating_sub(self.graphs.len()));
        }
    }

    /// Enforce the serialized size bounds by dropping optional data.
    pub fn sanitized(mut self) -> Self {
        if self.discovery_unavailable {
            self.graphs.clear();
            self.available_total = None;
            self.omitted = None;
        }
        while self.graphs.len() > Self::MAX_GRAPHS
            || (!self.graphs.is_empty() && self.graphs_byte_len() > Self::MAX_GRAPH_BYTES)
        {
            self.graphs.pop();
        }
        self.sync_omitted();
        if let Some(example) = &self.example
            && serde_json::to_string(example).map_or(0, |text| text.len()) > Self::MAX_BYTES
        {
            self.example = None;
        }
        while !self.graphs.is_empty()
            && serde_json::to_string(&self).is_ok_and(|text| text.len() > Self::MAX_BYTES)
        {
            self.graphs.pop();
            self.sync_omitted();
        }
        self
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// One actionable execution error with a stable category.
#[derive(Debug, Clone, PartialEq)]
pub struct AppError {
    pub category: ErrorCategory,
    pub message: String,
    pub reason: Option<ErrorReason>,
    /// Boxed: `Recovery` carries hint lists, and `AppError` is returned by
    /// value throughout the typed layer.
    pub recovery: Option<Box<Recovery>>,
}

impl AppError {
    pub fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
            reason: None,
            recovery: None,
        }
    }

    pub fn with_reason(mut self, reason: ErrorReason) -> Self {
        self.reason = Some(reason);
        self
    }

    pub fn with_recovery(mut self, recovery: Recovery) -> Self {
        self.recovery = Some(Box::new(recovery.sanitized()));
        self
    }

    pub fn with_reason_recovery(self, reason: ErrorReason, recovery: Recovery) -> Self {
        self.with_reason(reason).with_recovery(recovery)
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::InvalidArgument, message)
    }

    pub fn graph_required(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::GraphRequired, message).with_reason_recovery(
            ErrorReason::GraphRequired,
            Recovery::new(RecoveryAction::SelectGraph),
        )
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::NotFound, message)
    }

    /// A named graph could not be resolved (typed call site, not a node miss).
    pub fn graph_not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::NotFound, message).with_reason_recovery(
            ErrorReason::GraphNotFound,
            Recovery::new(RecoveryAction::SelectGraph),
        )
    }

    /// A node id does not exist in an existing graph.
    pub fn node_not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::NotFound, message).with_reason_recovery(
            ErrorReason::NodeNotFound,
            Recovery::new(RecoveryAction::CheckExistingNode),
        )
    }

    /// The node id already exists; inspect it instead of repeating the write.
    pub fn duplicate_id(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Conflict, message).with_reason_recovery(
            ErrorReason::DuplicateId,
            Recovery::new(RecoveryAction::CheckExistingNode),
        )
    }

    /// A mutation committed but its durability could not be confirmed.
    pub fn durability_uncertain(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::DurabilityUncertain, message).with_reason_recovery(
            ErrorReason::DurabilityUncertain,
            Recovery::new(RecoveryAction::InspectCommit),
        )
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Validation, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Conflict, message)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Io, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::Internal, message)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::io(error.to_string())
    }
}

impl From<anyhow::Error> for AppError {
    fn from(error: anyhow::Error) -> Self {
        Self::internal(format!("{error:#}"))
    }
}

/// Normalized command identifier shared by every presentation layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandId {
    Find,
    Get,
    NodeAdd,
    NodeModify,
    NodeRename,
    NodeRemove,
    EdgeAdd,
    EdgeAddBatch,
    EdgeRemove,
    NoteAdd,
    NoteList,
    NoteRemove,
    Stats,
    Schema,
    List,
    Check,
    Audit,
    GraphCreate,
    GraphList,
    GraphDiff,
    GraphMerge,
    Other(String),
}

impl CommandId {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Find => "find",
            Self::Get => "get",
            Self::NodeAdd => "node.add",
            Self::NodeModify => "node.modify",
            Self::NodeRename => "node.rename",
            Self::NodeRemove => "node.remove",
            Self::EdgeAdd => "edge.add",
            Self::EdgeAddBatch => "edge.add_batch",
            Self::EdgeRemove => "edge.remove",
            Self::NoteAdd => "note.add",
            Self::NoteList => "note.list",
            Self::NoteRemove => "note.remove",
            Self::Stats => "stats",
            Self::Schema => "schema",
            Self::List => "list",
            Self::Check => "check",
            Self::Audit => "audit",
            Self::GraphCreate => "graph.create",
            Self::GraphList => "graph.list",
            Self::GraphDiff => "graph.diff",
            Self::GraphMerge => "graph.merge",
            Self::Other(name) => name,
        }
    }

    fn from_graph_command(command: &crate::cli::GraphCommand) -> Self {
        use crate::cli::{EdgeCommand, GraphCommand, NodeCommand, NoteCommand};
        match command {
            GraphCommand::Node { command } => match command {
                NodeCommand::Find { .. } => Self::Find,
                NodeCommand::Get { .. } => Self::Get,
                NodeCommand::Add(_) => Self::NodeAdd,
                NodeCommand::Modify(_) => Self::NodeModify,
                NodeCommand::Rename { .. } => Self::NodeRename,
                NodeCommand::Remove { .. } => Self::NodeRemove,
            },
            GraphCommand::Edge { command } => match command {
                EdgeCommand::Add(_) => Self::EdgeAdd,
                EdgeCommand::AddBatch(_) => Self::EdgeAddBatch,
                EdgeCommand::Remove(_) => Self::EdgeRemove,
            },
            GraphCommand::Note { command } => match command {
                NoteCommand::Add(_) => Self::NoteAdd,
                NoteCommand::List(_) => Self::NoteList,
                NoteCommand::Remove { .. } => Self::NoteRemove,
            },
            GraphCommand::Stats(_) => Self::Stats,
            GraphCommand::Schema => Self::Schema,
            GraphCommand::List(_) => Self::List,
            GraphCommand::Check(_) => Self::Check,
            GraphCommand::Audit(_) => Self::Audit,
            other => Self::Other(graph_command_name(other)),
        }
    }
}

impl Serialize for CommandId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

pub fn command_id(command: &crate::cli::Command) -> CommandId {
    use crate::cli::Command;
    match command {
        Command::Init(_) => CommandId::Other("init".to_owned()),
        Command::Create { .. } => CommandId::GraphCreate,
        Command::Diff { .. } => CommandId::GraphDiff,
        Command::Merge { .. } => CommandId::GraphMerge,
        Command::List(_) => CommandId::GraphList,
        Command::Graph { command, .. } => CommandId::from_graph_command(command),
    }
}

/// Explicit graph scope of one execution; `None` means a global operation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Scope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<String>,
}

impl Scope {
    pub fn global() -> Self {
        Self { graph: None }
    }

    pub fn graph(name: impl Into<String>) -> Self {
        Self {
            graph: Some(name.into()),
        }
    }
}

/// One coded warning produced by a step or a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
}

/// Commit outcome attached to mutation results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitOutcome {
    pub status: CommitStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
}

impl CommitOutcome {
    pub fn committed() -> Self {
        Self {
            status: CommitStatus::Committed,
            warnings: Vec::new(),
        }
    }

    pub fn with_warnings(warnings: Vec<Warning>) -> Self {
        Self {
            status: CommitStatus::Committed,
            warnings,
        }
    }

    pub fn with_status(status: CommitStatus, warnings: Vec<Warning>) -> Self {
        Self { status, warnings }
    }
}

/// Stable warning codes propagated from storage/post-commit seams.
#[allow(dead_code)] // documented future-use codes in the warnings table
pub mod warning_code {
    pub const EVENT_LOG: &str = "event_log_failed";
    pub const HISTORY: &str = "history_failed";
    pub const INDEX: &str = "index_failed";
    pub const BACKUP: &str = "backup_failed";
    pub const DIR_SYNC: &str = "directory_sync_failed";
    pub const MIGRATION_REPORT: &str = "migration_report_failed";
    pub const INVALID_GRAPH_CANDIDATE: &str = "invalid_graph_candidate";
}

/// Durable commit outcome of one mutation step.
///
/// `committed` means the primary write reached durable storage.
/// `not_committed` means a definite pre-commit failure: nothing changed.
/// `durability_uncertain` means the primary write executed but a post-commit
/// artifact (backup, index, directory sync, event log) could not be confirmed,
/// so durability cannot be guaranteed. The mutation is not rolled back and must
/// never be retried automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommitStatus {
    Committed,
    NotCommitted,
    DurabilityUncertain,
}

impl CommitStatus {
    /// Whether this outcome represents a durable, successful write.
    pub fn is_committed(self) -> bool {
        matches!(self, Self::Committed)
    }

    /// Whether the step failed definitely before any primary change.
    pub fn is_not_committed(self) -> bool {
        matches!(self, Self::NotCommitted)
    }

    /// Whether the mutation executed but its durability cannot be confirmed.
    pub fn is_durability_uncertain(self) -> bool {
        matches!(self, Self::DurabilityUncertain)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FindHit {
    pub id: String,
    pub score: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FindQueryResult {
    pub query: String,
    pub total: usize,
    pub shown: usize,
    pub nodes: Vec<FindHit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FindResult {
    pub queries: Vec<FindQueryResult>,
    /// Reused by the renderer so a query is scored once per request.
    #[serde(skip)]
    pub evaluations: Vec<FindEvaluation>,
    /// Snapshot context shared with the renderer so adjacency/ID lookups
    /// are built once per request. Rendering falls back to building its
    /// own when absent (e.g. results constructed by hand).
    #[serde(skip)]
    pub context: Option<std::sync::Arc<crate::output::FindContext>>,
    #[serde(skip)]
    pub full: bool,
    #[serde(skip)]
    pub output_size: Option<usize>,
    #[serde(skip)]
    pub debug_score: bool,
    #[serde(skip)]
    pub json: bool,
}

impl FindResult {
    pub fn from_evaluations(
        evaluations: Vec<FindEvaluation>,
        full: bool,
        output_size: Option<usize>,
        debug_score: bool,
        json: bool,
    ) -> Self {
        let queries = evaluations
            .iter()
            .map(|evaluation| FindQueryResult {
                query: evaluation.query.clone(),
                total: evaluation.total,
                shown: evaluation.rows.len(),
                nodes: evaluation
                    .rows
                    .iter()
                    .map(|row| FindHit {
                        id: row.node.id.clone(),
                        score: row.score,
                    })
                    .collect(),
            })
            .collect();
        Self {
            queries,
            evaluations,
            context: None,
            full,
            output_size,
            debug_score,
            json,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GetResult {
    pub node: Node,
    #[serde(skip)]
    pub full: bool,
    #[serde(skip)]
    pub output_size: Option<usize>,
    #[serde(skip)]
    pub json: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValidationResult {
    pub header: String,
    pub report: ValidationReport,
    #[serde(skip)]
    pub errors_only: bool,
    #[serde(skip)]
    pub warnings_only: bool,
    #[serde(skip)]
    pub limit: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MutationKind {
    NodeAdd,
    NodeModify,
    NodeRename,
    NodeRemove,
    EdgeAdd,
    EdgeAddBatch,
    EdgeRemove,
    NoteAdd,
    NoteRemove,
    GraphCreate,
    GraphMerge,
    ImportCsv,
    ImportMarkdown,
    ImportJson,
    VectorImport,
}

/// Additive change counts for transfer-style mutations (import/merge).
#[derive(Debug, Clone, Default, Serialize)]
pub struct MutationCounts {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub added: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub updated: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skipped: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct MutationResult {
    pub operation: MutationKind,
    pub changed_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub removed_edges: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
    /// Target graph/artifact of a transfer mutation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Additive change counts for imports and merges.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<MutationCounts>,
    pub commit: CommitOutcome,
    #[serde(skip)]
    pub batch: Option<BatchCounts>,
}

impl MutationResult {
    pub fn committed(kind: MutationKind, changed_ids: Vec<String>) -> Self {
        Self {
            operation: kind,
            changed_ids,
            removed_edges: 0,
            details: Vec::new(),
            target: None,
            counts: None,
            commit: CommitOutcome::committed(),
            batch: None,
        }
    }

    pub fn with_commit(mut self, commit: CommitOutcome) -> Self {
        self.commit = commit;
        self
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_counts(mut self, counts: MutationCounts) -> Self {
        self.counts = Some(counts);
        self
    }
}

impl Default for MutationResult {
    fn default() -> Self {
        Self::committed(MutationKind::NodeAdd, Vec::new())
    }
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

#[derive(Debug, Clone)]
pub struct BatchCounts {
    pub added: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphListEntry {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphListResult {
    pub graphs: Vec<GraphListEntry>,
    /// Bounded diagnostics for invalid graph candidates that were skipped
    /// during discovery (at most five warnings; `skipped` keeps the total).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skipped: usize,
    #[serde(skip)]
    pub full: bool,
    #[serde(skip)]
    pub json: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TextResult {
    #[serde(skip)]
    pub text: String,
}

/// Typed result of `quality review`. The CLI JSON and MCP structured data are
/// both rendered from this one value, never from a pre-serialized string.
#[derive(Debug, Clone, Serialize)]
pub struct ReviewResult {
    pub report: crate::review::ReviewReport,
    #[serde(skip)]
    pub json: bool,
}

/// Typed result of a KQL query.
#[derive(Debug, Clone, Serialize)]
pub struct KqlResult {
    pub response: crate::kql::KqlResponse,
    #[serde(skip)]
    pub query: String,
    #[serde(skip)]
    pub json: bool,
}

/// Typed result of a vector query/list operation with real floating scores.
#[derive(Debug, Clone, Serialize)]
pub struct VectorFindResult {
    pub results: Vec<VectorFindHit>,
    #[serde(skip)]
    pub json: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VectorFindHit {
    pub id: String,
    pub score: f32,
}

/// A machine-readable structured result for read-only reports that already
/// expose a JSON domain shape (baseline, quality sub-reports). `value` is the
/// native typed payload, never a pre-serialized JSON string.
#[derive(Debug, Clone, Serialize)]
pub struct MachineResult {
    pub value: serde_json::Value,
    #[serde(skip)]
    pub json: bool,
    #[serde(skip)]
    pub text: String,
}

/// Typed shared-search result. Native over MCP; `text` is the CLI rendering.
#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub response: crate::search::SearchResponse,
    #[serde(skip)]
    pub json: bool,
    #[serde(skip)]
    pub text: String,
}

/// Typed result data of one normalized command.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResultData {
    Find(FindResult),
    Get(Box<GetResult>),
    Stats(crate::analysis::StatsSnapshot),
    Validation(ValidationResult),
    Mutation(MutationResult),
    GraphList(GraphListResult),
    Review(Box<ReviewResult>),
    Kql(Box<KqlResult>),
    VectorFind(VectorFindResult),
    Machine(Box<MachineResult>),
    Search(Box<SearchResult>),
    Text(TextResult),
}

/// One executed command: typed data, scope and normalized identifier.
#[derive(Debug, Clone, Serialize)]
pub struct ApplicationResult {
    /// Additive schema version of the structured payload. Clients ignore
    /// unknown future fields; this documents the current shape as version 1.
    #[serde(default, skip_serializing_if = "is_default_schema")]
    pub schema_version: u32,
    pub command: CommandId,
    #[serde(flatten)]
    pub scope: Scope,
    pub data: ResultData,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitOutcome>,
}

fn is_default_schema(version: &u32) -> bool {
    *version == 0
}

impl ApplicationResult {
    pub fn new(command: CommandId, scope: Scope, data: ResultData) -> Self {
        let commit = match &data {
            ResultData::Mutation(mutation) => Some(mutation.commit.clone()),
            _ => None,
        };
        Self {
            schema_version: 1,
            command,
            scope,
            data,
            warnings: Vec::new(),
            commit,
        }
    }

    pub fn text(command: CommandId, scope: Scope, text: String) -> Self {
        Self::new(command, scope, ResultData::Text(TextResult { text }))
    }
}

/// Result of execution plus its CLI text rendering.
#[derive(Debug, Clone)]
pub struct ExecutionOutcome {
    pub result: ApplicationResult,
    pub rendered: String,
}

fn graph_command_name(command: &crate::cli::GraphCommand) -> String {
    use crate::cli::GraphCommand;
    let name = match command {
        GraphCommand::Node { .. } => "node",
        GraphCommand::Edge { .. } => "edge",
        GraphCommand::Note { .. } => "note",
        GraphCommand::Stats(_) => "stats",
        GraphCommand::Schema => "schema",
        GraphCommand::List(_) => "list",
        GraphCommand::Check(_) => "check",
        GraphCommand::Audit(_) => "audit",
        GraphCommand::Quality { .. } => "quality",
        GraphCommand::MissingDescriptions(_) => "missing-descriptions",
        GraphCommand::MissingFacts(_) => "missing-facts",
        GraphCommand::Duplicates(_) => "duplicates",
        GraphCommand::EdgeGaps(_) => "edge-gaps",
        GraphCommand::Clusters(_) => "clusters",
        GraphCommand::ExportHtml(_) => "export-html",
        GraphCommand::AccessLog(_) => "access-log",
        GraphCommand::AccessStats(_) => "access-stats",
        GraphCommand::AccessPaths(_) => "access-paths",
        GraphCommand::ImportCsv(_) => "import-csv",
        GraphCommand::ImportMarkdown(_) => "import-md",
        GraphCommand::Kql(_) => "kql",
        GraphCommand::Annotate(_) => "annotate",
        GraphCommand::Facts(_) => "facts",
        GraphCommand::ExportJson(_) => "export-json",
        GraphCommand::ImportJson(_) => "import-json",
        GraphCommand::ExportDot(_) => "export-dot",
        GraphCommand::ExportMermaid(_) => "export-mermaid",
        GraphCommand::ExportGraphml(_) => "export-graphml",
        GraphCommand::ExportMd(_) => "export-md",
        GraphCommand::Split(_) => "split",
        GraphCommand::Vector { .. } => "vectors",
        GraphCommand::AsOf(_) => "as-of",
        GraphCommand::History(_) => "history",
        GraphCommand::Timeline(_) => "timeline",
        GraphCommand::DiffAsOf(_) => "diff-as-of",
        GraphCommand::Baseline(_) => "baseline",
        GraphCommand::ScoreAll(_) => "score-all",
    };
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_categories_are_stable_strings() {
        assert_eq!(ErrorCategory::InvalidArgument.as_str(), "invalid_argument");
        assert_eq!(ErrorCategory::GraphRequired.as_str(), "graph_required");
        assert_eq!(ErrorCategory::NotFound.as_str(), "not_found");
        assert_eq!(ErrorCategory::Validation.as_str(), "validation");
        assert_eq!(ErrorCategory::Conflict.as_str(), "conflict");
        assert_eq!(ErrorCategory::Io.as_str(), "io");
        assert_eq!(ErrorCategory::Internal.as_str(), "internal");
        assert_eq!(
            ErrorCategory::DurabilityUncertain.as_str(),
            "durability_uncertain"
        );
    }

    #[test]
    fn result_serializes_command_scope_and_tagged_data() {
        let result = ApplicationResult::text(
            CommandId::Find,
            Scope::graph("fridge"),
            "? query\n".to_owned(),
        );
        let value = serde_json::to_value(result).expect("serialize");
        assert_eq!(value["command"], "find");
        assert_eq!(value["graph"], "fridge");
        assert_eq!(value["data"]["kind"], "text");
    }

    #[test]
    fn find_result_serializes_ordered_ids_and_scores() {
        use crate::graph::{GraphFile, Node};
        use crate::output::evaluate_find;

        let mut graph = GraphFile::new("test");
        graph.nodes.push(Node {
            id: "concept:alpha".to_owned(),
            r#type: "Concept".to_owned(),
            name: "Alpha".to_owned(),
            properties: Default::default(),
            source_files: Vec::new(),
        });
        let evaluation = evaluate_find(
            &graph,
            "alpha",
            5,
            false,
            false,
            crate::output::FindMode::Fuzzy,
            None,
            None,
        );
        let result = ResultData::Find(FindResult::from_evaluations(
            vec![evaluation],
            false,
            None,
            false,
            false,
        ));
        let value = serde_json::to_value(result).expect("serialize");
        assert_eq!(value["kind"], "find");
        assert_eq!(value["queries"][0]["nodes"][0]["id"], "concept:alpha");
        assert_eq!(value["queries"][0]["shown"], 1);
        assert_eq!(value["queries"][0]["total"], 1);
    }

    #[test]
    fn mutation_serializes_commit_status_and_changed_ids() {
        let mutation =
            MutationResult::committed(MutationKind::NodeAdd, vec!["concept:fridge".to_owned()]);
        let value = serde_json::to_value(mutation).expect("serialize");
        assert_eq!(value["operation"], "node_add");
        assert_eq!(value["changed_ids"][0], "concept:fridge");
        assert_eq!(value["commit"]["status"], "committed");
    }

    #[test]
    fn every_result_variant_has_a_stable_serialized_tag() {
        use crate::analysis::StatsSnapshot;
        use crate::graph::Node;

        let node = Node {
            id: "concept:a".to_owned(),
            r#type: "Concept".to_owned(),
            name: "A".to_owned(),
            properties: Default::default(),
            source_files: Vec::new(),
        };
        let variants = [
            ResultData::Get(Box::new(GetResult {
                node,
                full: false,
                output_size: None,
                json: false,
            })),
            ResultData::Stats(StatsSnapshot {
                nodes: 1,
                edges: 0,
                by_type: None,
                by_relation: None,
                sources: None,
            }),
            ResultData::Validation(ValidationResult {
                header: "check".to_owned(),
                report: ValidationReport {
                    errors: Vec::new(),
                    warnings: Vec::new(),
                    issues: Vec::new(),
                },
                errors_only: false,
                warnings_only: false,
                limit: 50,
            }),
            ResultData::GraphList(GraphListResult {
                graphs: Vec::new(),
                warnings: Vec::new(),
                skipped: 0,
                full: false,
                json: false,
            }),
            ResultData::Text(TextResult {
                text: "text".to_owned(),
            }),
        ];
        let kinds: Vec<String> = variants
            .iter()
            .map(|variant| {
                let value = serde_json::to_value(variant).expect("serialize");
                value["kind"].as_str().expect("kind").to_owned()
            })
            .collect();
        assert_eq!(
            kinds,
            vec!["get", "stats", "validation", "graph_list", "text"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn app_error_display_is_the_message() {
        let error = AppError::not_found("node not found: concept:missing");
        assert_eq!(error.to_string(), "node not found: concept:missing");
        assert_eq!(error.category, ErrorCategory::NotFound);
    }

    #[test]
    fn commit_status_serializes_as_snake_case() {
        let committed = serde_json::to_value(CommitStatus::Committed).expect("serialize");
        let not_committed = serde_json::to_value(CommitStatus::NotCommitted).expect("serialize");
        let uncertain = serde_json::to_value(CommitStatus::DurabilityUncertain).expect("serialize");
        assert_eq!(committed, "committed");
        assert_eq!(not_committed, "not_committed");
        assert_eq!(uncertain, "durability_uncertain");
        assert!(CommitStatus::Committed.is_committed());
        assert!(!CommitStatus::NotCommitted.is_committed());
        assert!(CommitStatus::DurabilityUncertain.is_durability_uncertain());
    }

    #[test]
    fn warning_serializes_with_code_and_message() {
        let warning = Warning {
            code: warning_code::EVENT_LOG.to_owned(),
            message: "event log entry was not written".to_owned(),
        };
        let value = serde_json::to_value(warning).expect("serialize");
        assert_eq!(value["code"], "event_log_failed");
        assert_eq!(value["message"], "event log entry was not written");
    }

    #[test]
    fn application_result_carries_schema_version_one() {
        let result = ApplicationResult::text(
            CommandId::Find,
            Scope::graph("fridge"),
            "? query\n".to_owned(),
        );
        let value = serde_json::to_value(result).expect("serialize");
        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["command"], "find");
        assert_eq!(value["data"]["kind"], "text");
    }

    #[test]
    fn vector_find_preserves_fractional_scores() {
        let result = ResultData::VectorFind(VectorFindResult {
            results: vec![VectorFindHit {
                id: "concept:a".to_owned(),
                score: 0.25,
            }],
            json: true,
        });
        let value = serde_json::to_value(result).expect("serialize");
        let score = value["results"][0]["score"].as_f64().expect("score");
        assert!((score - 0.25).abs() < f64::EPSILON);
    }

    #[test]
    fn mutation_commit_propagates_status_and_coded_warnings() {
        let warning = Warning {
            code: warning_code::DIR_SYNC.to_owned(),
            message: "directory sync could not be confirmed".to_owned(),
        };
        let mutation =
            MutationResult::committed(MutationKind::NodeAdd, vec!["concept:fridge".to_owned()])
                .with_commit(CommitOutcome::with_status(
                    CommitStatus::DurabilityUncertain,
                    vec![warning],
                ));
        let value = serde_json::to_value(mutation).expect("serialize");
        assert_eq!(value["commit"]["status"], "durability_uncertain");
        assert_eq!(
            value["commit"]["warnings"][0]["code"],
            "directory_sync_failed"
        );
        assert_eq!(value["changed_ids"][0], "concept:fridge");
    }
}
