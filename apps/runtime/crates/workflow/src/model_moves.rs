//! What the person says of a line in a task's thread that Auto moved its lead to a lighter model
//! (packages/runtime/src/workflow/reviews/fastLane.ts). Keeping the model chooses the lead again, which the sessions' layer
//! does; so far, the keep undone.

use althar_domain::ThreadItemKind;
use althar_record::{Writing, sql};
use althar_rt_store::items::{Content, update_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

/// Puts the move Auto made again: the task's lead may move to the lighter model at its next step.
pub fn undo(writing: &Writing<'_>, item_id: &str) -> Result<(), ActError> {
    let row: Option<(String, String)> = writing.read(|connection| {
        let line =
            "SELECT project_id, content FROM thread_items WHERE id = ?1 AND kind = 'model_move'";
        first(connection, line, [item_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(ActError::from)
    })?;
    // Whole, or as it was kept where it isn't, which is read as far as it goes.
    let found = row.and_then(|(project_id, content)| {
        Some((
            project_id,
            Content::read(ThreadItemKind::ModelMove, &content)?,
        ))
    });
    let (project_id, mut content) = found.ok_or_else(|| {
        ActError::Read(ReadError::Refused {
            by: "FastLaneRefused",
            words: "That line isn’t here any more.".to_owned(),
        })
    })?;
    if let Some(task_id) = content.text_of("taskId").filter(|id| !id.is_empty()) {
        writing.run(
            sql!("DELETE FROM task_model_keeps WHERE task_id = ?1"),
            [task_id],
        )?;
    }
    // Written back as it was read, whatever its shape, with the keep let go.
    content.set("kept", false);
    update_item(writing, &project_id, item_id, &content)?;
    Ok(())
}
