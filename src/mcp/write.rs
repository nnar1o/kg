//! Typed MCP node creation (`kg_node_add`).
//!
//! Builds a typed `Cli`/`Command::Graph`/`NodeCommand::Add` value directly
//! from JSON fields and runs it through the shared application boundary
//! (`crate::run_typed_cli`). Field data is never rendered into a script or
//! argv string, so quotes, spaces, semicolons and newlines stay literal.
//! Graph scope, validation, locking and commit come from the one shared
//! mutation path; this module only validates the typed DTO, resolves scope
//! (explicit argument or the server's immutable instance default) and maps
//! the typed outcome onto the receipt shape.

use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::contract::{
    AppError, CommitOutcome, CommitStatus, ErrorCategory, ErrorReason, Recovery, RecoveryAction,
    ResultData,
};
use crate::cli::{AddNodeArgs, Cli, Command, GraphCommand, NodeCommand};
use crate::mcp::script::{StepError, discover_graph_names};
use crate::validate::{
    VALID_PROVENANCE_CODES, is_valid_iso_date, is_valid_iso_utc_timestamp,
    normalize_source_reference, validate_source_reference,
};

/// Typed arguments for `kg_node_add`.
///
/// Every field is optional at the serde layer so missing or invalid values
/// become coded tool results (`not_committed`) instead of protocol errors;
/// [`add_node`] validates required fields, types, ranges, dates and unknown
/// fields before any mutation.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct NodeAddArgs {
    #[schemars(
        description = "Graph to create the node in. Omit to use the server's immutable configured default graph; an explicit graph never falls back to another graph."
    )]
    pub graph: Option<String>,
    #[schemars(description = "Required node id with matching type marker, e.g. concept:fridge.")]
    pub id: Option<String>,
    #[serde(rename = "type")]
    #[schemars(description = "Required node type, e.g. Concept. See kg_schema for valid types.")]
    pub node_type: Option<String>,
    #[schemars(description = "Required display name. Literal text; quoting is never interpreted.")]
    pub name: Option<String>,
    #[schemars(description = "Required description. Literal text.")]
    pub description: Option<String>,
    #[schemars(description = "Required domain area, e.g. kitchen.")]
    pub domain_area: Option<String>,
    #[schemars(description = "Required provenance code: U, D, A or G.")]
    pub provenance: Option<String>,
    #[schemars(description = "Optional confidence in 0..1 (default 0.8).")]
    pub confidence: Option<f64>,
    #[schemars(description = "Optional importance in 0..1 (default 0.5).")]
    pub importance: Option<f64>,
    #[schemars(
        description = "Optional creation timestamp YYYY-MM-DDTHH:MM:SSZ (default: current UTC)."
    )]
    pub created_at: Option<String>,
    #[schemars(description = "Optional validity start (YYYY-MM-DD or YYYY-MM-DDTHH:MM:SSZ).")]
    pub valid_from: Option<String>,
    #[schemars(description = "Optional validity end (YYYY-MM-DD or YYYY-MM-DDTHH:MM:SSZ).")]
    pub valid_to: Option<String>,
    #[schemars(description = "Optional key facts. Literal strings, stored verbatim.")]
    pub facts: Option<Vec<String>>,
    #[schemars(description = "Optional aliases. Literal strings, stored verbatim.")]
    pub aliases: Option<Vec<String>>,
    #[schemars(
        description = "Required nonempty source references, e.g. \"DOC docs/file.md\". Stored via the shared source normalization/validation."
    )]
    pub sources: Option<Vec<String>>,
    /// Unknown fields land here so they can be rejected as a coded error
    /// instead of silently ignored.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

/// One `kg_node_add` call outcome: the native receipt shared by the text
/// content, whether the tool result is an error, and the text rendering.
#[derive(Debug, Clone)]
pub struct NodeAddOutcome {
    pub receipt: Value,
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug)]
struct ValidatedAdd {
    id: String,
    node_type: String,
    name: String,
    description: String,
    domain_area: String,
    provenance: String,
    confidence: Option<f64>,
    importance: f64,
    created_at: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    facts: Vec<String>,
    aliases: Vec<String>,
    sources: Vec<String>,
}

fn missing_field(field: &str) -> AppError {
    AppError::validation(format!("{field} is required")).with_reason_recovery(
        ErrorReason::MissingField,
        Recovery::new(RecoveryAction::CorrectArguments),
    )
}

fn invalid_value(field: &str, detail: impl std::fmt::Display) -> AppError {
    AppError::validation(format!("{field}: {detail}")).with_reason_recovery(
        ErrorReason::InvalidValue,
        Recovery::new(RecoveryAction::CorrectArguments),
    )
}

fn required_string(value: &Option<String>, field: &str) -> Result<String, AppError> {
    match value {
        Some(value) if !value.trim().is_empty() => Ok(value.clone()),
        _ => Err(missing_field(field)),
    }
}

fn optional_unit_in_range(value: Option<f64>, field: &str, default: f64) -> Result<f64, AppError> {
    let value = value.unwrap_or(default);
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(invalid_value(
            field,
            format!("must be a finite number in range 0..1, got {value}"),
        ));
    }
    Ok(value)
}

fn optional_validity_date(value: Option<String>, field: &str) -> Result<Option<String>, AppError> {
    match value {
        Some(value) if !value.trim().is_empty() => {
            if is_valid_iso_date(&value) || is_valid_iso_utc_timestamp(&value) {
                Ok(Some(value))
            } else {
                Err(invalid_value(
                    field,
                    format!("must use YYYY-MM-DD or YYYY-MM-DDTHH:MM:SSZ format, got {value}"),
                ))
            }
        }
        _ => Ok(None),
    }
}

fn validate_args(args: &NodeAddArgs) -> Result<ValidatedAdd, AppError> {
    if !args.extra.is_empty() {
        let mut unknown: Vec<&str> = args.extra.keys().map(String::as_str).collect();
        unknown.sort();
        return Err(AppError::invalid_argument(format!(
            "unknown field(s): {}",
            unknown.join(", ")
        ))
        .with_reason_recovery(
            ErrorReason::InvalidSyntax,
            Recovery::new(RecoveryAction::CorrectArguments),
        ));
    }

    let id = required_string(&args.id, "id")?;
    let node_type = required_string(&args.node_type, "type")?;
    let name = required_string(&args.name, "name")?;
    let description = required_string(&args.description, "description")?;
    let domain_area = required_string(&args.domain_area, "domain_area")?;
    let provenance = required_string(&args.provenance, "provenance")?;
    if !VALID_PROVENANCE_CODES.contains(&provenance.as_str()) {
        return Err(invalid_value(
            "provenance",
            format!(
                "must be one of: {}, got {provenance}",
                VALID_PROVENANCE_CODES.join(", ")
            ),
        ));
    }

    let Some(sources) = &args.sources else {
        return Err(missing_field("sources"));
    };
    if sources.is_empty() {
        return Err(invalid_value(
            "sources",
            "must be a nonempty array of source references",
        ));
    }
    for source in sources {
        let normalized = normalize_source_reference(source);
        validate_source_reference(&normalized).map_err(|error| invalid_value("source", error))?;
    }

    let confidence = match args.confidence {
        Some(value) => Some(optional_unit_in_range(Some(value), "confidence", 0.8)?),
        None => None,
    };
    let importance = optional_unit_in_range(args.importance, "importance", 0.5)?;

    let created_at = match &args.created_at {
        Some(value) if !value.trim().is_empty() => {
            if !is_valid_iso_utc_timestamp(value) {
                return Err(invalid_value(
                    "created_at",
                    format!("must use UTC format YYYY-MM-DDTHH:MM:SSZ, got {value}"),
                ));
            }
            Some(value.clone())
        }
        _ => None,
    };

    Ok(ValidatedAdd {
        id,
        node_type,
        name,
        description,
        domain_area,
        provenance,
        confidence,
        importance,
        created_at,
        valid_from: optional_validity_date(args.valid_from.clone(), "valid_from")?,
        valid_to: optional_validity_date(args.valid_to.clone(), "valid_to")?,
        facts: args.facts.clone().unwrap_or_default(),
        aliases: args.aliases.clone().unwrap_or_default(),
        sources: sources.clone(),
    })
}

/// Resolve the target graph: an explicit non-blank argument wins, otherwise
/// the server's immutable instance default. Never falls back to another
/// graph and never leaks scope between calls.
fn resolve_graph(
    explicit: &Option<String>,
    default_graph: Option<&str>,
) -> Result<String, AppError> {
    match explicit {
        Some(graph) if !graph.trim().is_empty() => return Ok(graph.clone()),
        Some(_) => {
            return Err(
                AppError::invalid_argument("graph must be a non-empty graph name")
                    .with_reason_recovery(
                        ErrorReason::InvalidValue,
                        Recovery::new(RecoveryAction::CorrectArguments),
                    ),
            );
        }
        None => {}
    }
    match default_graph {
        Some(graph) if !graph.trim().is_empty() => Ok(graph.to_owned()),
        _ => Err(AppError::graph_required(
            crate::mcp::scope::graph_required_message(),
        )),
    }
}

fn receipt_error(
    graph: Option<&str>,
    id: Option<&str>,
    error: StepError,
    commit: Option<CommitOutcome>,
    warnings: Vec<crate::app::contract::Warning>,
) -> NodeAddOutcome {
    let mut receipt = json!({
        "status": "error",
        "error": serde_json::to_value(&error).unwrap_or(Value::Null),
        "warnings": warnings,
    });
    if let Some(graph) = graph {
        receipt["graph"] = json!(graph);
    }
    if let Some(id) = id {
        receipt["id"] = json!(id);
    }
    if let Some(commit) = commit {
        receipt["commit"] = serde_json::to_value(commit).unwrap_or(Value::Null);
    }
    let message = error.message.clone();
    NodeAddOutcome {
        receipt,
        text: format!("ERROR: {message}\n"),
        is_error: true,
    }
}

fn not_committed() -> CommitOutcome {
    CommitOutcome::with_status(CommitStatus::NotCommitted, Vec::new())
}

/// Create one node from typed arguments. Never upserts, never retries an
/// uncertain commit and never mutates a graph other than the resolved one.
pub fn add_node(cwd: &Path, default_graph: Option<&str>, args: NodeAddArgs) -> NodeAddOutcome {
    let graph = match resolve_graph(&args.graph, default_graph) {
        Ok(graph) => graph,
        Err(error) => {
            let mut step = StepError::from_app(&error);
            if error.category == ErrorCategory::GraphRequired {
                step = StepError::new(ErrorCategory::GraphRequired, error.message.clone())
                    .with_reason_recovery(
                        ErrorReason::GraphRequired,
                        Recovery::new(RecoveryAction::SelectGraph)
                            .with_graphs(discover_graph_names(cwd)),
                    );
            }
            return receipt_error(None, None, step, Some(not_committed()), Vec::new());
        }
    };

    let validated = match validate_args(&args) {
        Ok(validated) => validated,
        Err(error) => {
            return receipt_error(
                Some(&graph),
                None,
                StepError::from_app(&error),
                Some(not_committed()),
                Vec::new(),
            );
        }
    };

    let cli = Cli {
        event_log: false,
        command: Command::Graph {
            graph: graph.clone(),
            legacy: false,
            command: GraphCommand::Node {
                command: NodeCommand::Add(AddNodeArgs {
                    id: validated.id,
                    node_type: validated.node_type,
                    name: validated.name,
                    description: Some(validated.description),
                    domain_area: Some(validated.domain_area),
                    provenance: Some(validated.provenance),
                    confidence: validated.confidence,
                    created_at: validated.created_at,
                    importance: validated.importance,
                    fact: validated.facts,
                    alias: validated.aliases,
                    source: validated.sources,
                    valid_from: validated.valid_from,
                    valid_to: validated.valid_to,
                }),
            },
        },
    };

    let outcome = match crate::run_typed_cli(cli, cwd) {
        Ok(outcome) => outcome,
        Err(error) => {
            let step = StepError::from_app(&error).with_graph_hints(cwd);
            return receipt_error(Some(&graph), None, step, Some(not_committed()), Vec::new());
        }
    };

    let mutation = match &outcome.result.data {
        ResultData::Mutation(mutation) => mutation.clone(),
        _ => {
            let step = StepError::new(
                ErrorCategory::Internal,
                "node.add returned a non-mutation result",
            )
            .with_reason_recovery(
                ErrorReason::InvalidValue,
                Recovery::new(RecoveryAction::InspectFailure),
            );
            return receipt_error(Some(&graph), None, step, Some(not_committed()), Vec::new());
        }
    };

    let changed_id = mutation.changed_ids.first().cloned();
    let mut warnings = outcome.result.warnings.clone();
    warnings.extend(mutation.commit.warnings.iter().cloned());

    match mutation.commit.status {
        CommitStatus::Committed => NodeAddOutcome {
            receipt: json!({
                "status": "ok",
                "graph": graph,
                "id": changed_id,
                "operation": "node.add",
                "commit": mutation.commit,
                "warnings": warnings,
            }),
            text: outcome.rendered,
            is_error: false,
        },
        CommitStatus::DurabilityUncertain => {
            let message = mutation
                .commit
                .warnings
                .first()
                .map(|warning| warning.message.clone())
                .unwrap_or_else(|| {
                    "mutation reached primary commit but durability is unconfirmed".to_owned()
                });
            let step = StepError::new(ErrorCategory::DurabilityUncertain, message)
                .with_reason_recovery(
                    ErrorReason::DurabilityUncertain,
                    Recovery::new(RecoveryAction::InspectCommit),
                );
            receipt_error(
                Some(&graph),
                changed_id.as_deref(),
                step,
                Some(mutation.commit),
                warnings,
            )
        }
        CommitStatus::NotCommitted => {
            let step = StepError::new(
                ErrorCategory::Internal,
                "mutation returned not_committed without an error",
            )
            .with_reason_recovery(
                ErrorReason::InvalidValue,
                Recovery::new(RecoveryAction::InspectFailure),
            );
            receipt_error(
                Some(&graph),
                changed_id.as_deref(),
                step,
                Some(mutation.commit),
                warnings,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> NodeAddArgs {
        serde_json::from_value(json!({
            "graph": "g",
            "id": "concept:x",
            "type": "Concept",
            "name": "X",
            "description": "desc",
            "domain_area": "d",
            "provenance": "U",
            "sources": ["DOC docs/x.md"]
        }))
        .expect("valid args")
    }

    #[test]
    fn missing_required_field_names_the_field() {
        let mut args = valid();
        args.name = None;
        let error = validate_args(&args).expect_err("missing name");
        assert_eq!(error.category, ErrorCategory::Validation);
        assert_eq!(error.reason, Some(ErrorReason::MissingField));
        assert!(error.message.contains("name"), "{}", error.message);
    }

    #[test]
    fn unknown_fields_are_rejected_by_name() {
        let mut args = valid();
        args.extra.insert("bogus".to_owned(), json!(1));
        let error = validate_args(&args).expect_err("unknown field");
        assert_eq!(error.category, ErrorCategory::InvalidArgument);
        assert!(error.message.contains("bogus"), "{}", error.message);
    }

    #[test]
    fn out_of_range_numbers_are_invalid_values() {
        let mut args = valid();
        args.confidence = Some(f64::NAN);
        let error = validate_args(&args).expect_err("NaN confidence");
        assert_eq!(error.reason, Some(ErrorReason::InvalidValue));

        let mut args = valid();
        args.importance = Some(1.5);
        let error = validate_args(&args).expect_err("importance range");
        assert!(error.message.contains("importance"), "{}", error.message);
    }

    #[test]
    fn blank_optional_dates_are_unset_not_errors() {
        let mut args = valid();
        args.valid_from = Some("  ".to_owned());
        let validated = validate_args(&args).expect("blank valid_from is unset");
        assert_eq!(validated.valid_from, None);
    }
}
