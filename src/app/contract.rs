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

pub type AppResult<T> = Result<T, AppError>;

/// One actionable execution error with a stable category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    pub category: ErrorCategory,
    pub message: String,
}

impl AppError {
    pub fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
        }
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::InvalidArgument, message)
    }

    pub fn graph_required(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::GraphRequired, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCategory::NotFound, message)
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

/// Commit outcome attached to mutation results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitOutcome {
    pub status: CommitStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl CommitOutcome {
    pub fn committed() -> Self {
        Self {
            status: CommitStatus::Committed,
            warnings: Vec::new(),
        }
    }

    pub fn with_warnings(warnings: Vec<String>) -> Self {
        Self {
            status: CommitStatus::Committed,
            warnings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommitStatus {
    Committed,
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
}

#[derive(Debug, Clone, Serialize)]
pub struct MutationResult {
    pub operation: MutationKind,
    pub changed_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub removed_edges: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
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
            commit: CommitOutcome::committed(),
            batch: None,
        }
    }

    pub fn with_commit(mut self, commit: CommitOutcome) -> Self {
        self.commit = commit;
        self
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
    Text(TextResult),
}

/// One executed command: typed data, scope and normalized identifier.
#[derive(Debug, Clone, Serialize)]
pub struct ApplicationResult {
    pub command: CommandId,
    #[serde(flatten)]
    pub scope: Scope,
    pub data: ResultData,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitOutcome>,
}

impl ApplicationResult {
    pub fn new(command: CommandId, scope: Scope, data: ResultData) -> Self {
        let commit = match &data {
            ResultData::Mutation(mutation) => Some(mutation.commit.clone()),
            _ => None,
        };
        Self {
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
}
