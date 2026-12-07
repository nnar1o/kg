use crate::app::contract::{
    AppError, AppResult, CommitOutcome, MutationKind, MutationResult, ResultData, TextResult,
};
use crate::cli::NoteCommand;
use crate::graph::GraphFile;
use crate::schema::GraphSchema;
use crate::storage::GraphStore;

pub(crate) struct GraphNoteContext<'a> {
    pub(crate) path: &'a std::path::Path,
    pub(crate) graph_file: &'a mut GraphFile,
    pub(crate) store: &'a dyn GraphStore,
    pub(crate) schema: Option<&'a GraphSchema>,
}

pub(crate) fn execute_note(
    command: NoteCommand,
    context: GraphNoteContext<'_>,
) -> AppResult<ResultData> {
    match command {
        NoteCommand::Add(args) => {
            let note = crate::build_note(context.graph_file, args)?;
            context.graph_file.notes.push(note.clone());
            crate::commit::commit_graph(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
            )?;
            let warnings = crate::append_event_after_commit(
                context.path,
                "note.add",
                Some(note.id.clone()),
                context.graph_file,
            )
            .into_iter()
            .collect();
            Ok(ResultData::Mutation(
                MutationResult::committed(MutationKind::NoteAdd, vec![note.id])
                    .with_commit(CommitOutcome::with_warnings(warnings)),
            ))
        }
        NoteCommand::List(args) => Ok(ResultData::Text(TextResult {
            text: crate::render_note_list(context.graph_file, &args),
        })),
        NoteCommand::Remove { id } => {
            let before = context.graph_file.notes.len();
            context.graph_file.notes.retain(|note| note.id != id);
            let removed = before.saturating_sub(context.graph_file.notes.len());
            if removed == 0 {
                return Err(AppError::not_found(format!("note not found: {id}")));
            }
            crate::commit::commit_graph(
                context.store,
                context.path,
                context.graph_file,
                context.schema,
            )?;
            let warnings = crate::append_event_after_commit(
                context.path,
                "note.remove",
                Some(id.clone()),
                context.graph_file,
            )
            .into_iter()
            .collect();
            Ok(ResultData::Mutation(
                MutationResult::committed(MutationKind::NoteRemove, vec![id])
                    .with_commit(CommitOutcome::with_warnings(warnings)),
            ))
        }
    }
}
