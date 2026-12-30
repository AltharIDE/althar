//! What the person says of a line in a task's thread that Auto moved its lead to a lighter model
//! (packages/runtime/src/workflow/reviews/fastLane.ts): keep the model it had, or let that keep go.

use althar_domain::ThreadItemKind;
use althar_record::{Writing, sql};
use althar_rt_store::items::{Content, update_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

fn refused(words: &str) -> ActError {
    ActError::Read(ReadError::Refused {
        by: "FastLaneRefused",
        words: words.to_owned(),
    })
}

/// A line of a model move with its project, whole, or as it was kept where it isn't, which is read as far as it goes.
fn move_line(writing: &Writing<'_>, item_id: &str) -> Result<(String, Content), ActError> {
    let row: Option<(String, String)> = writing.read(|connection| {
        let line =
            "SELECT project_id, content FROM thread_items WHERE id = ?1 AND kind = 'model_move'";
        first(connection, line, [item_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(ActError::from)
    })?;
    let found = row.and_then(|(project_id, content)| {
        Some((
            project_id,
            Content::read(ThreadItemKind::ModelMove, &content)?,
        ))
    });
    found.ok_or_else(|| refused("That line isn’t here any more."))
}

/// The lead a task keeps, for its thread to be led by from its next turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// The task's own thread; none for a task that is gone.
    pub thread_id: Option<String>,
    pub agent_id: String,
    pub model: String,
}

/// Keeps the model a task's lead had before Auto moved it: Auto moves it no more. The keep and what its line says of it are
/// one write; leading the thread again is the sessions'.
pub fn keep(writing: &Writing<'_>, item_id: &str) -> Result<Kept, ActError> {
    let (project_id, mut content) = move_line(writing, item_id)?;
    let named = |text: Option<&str>| text.filter(|text| !text.is_empty()).map(str::to_owned);
    let from = content.get("from");
    let of = |name: &str| named(from.and_then(|from| from.text_of(name)));
    let task_id = named(content.text_of("taskId"));
    let (Some(task_id), Some(agent_id), Some(model)) = (task_id, of("agentId"), of("model")) else {
        return Err(refused("That line names no model to keep."));
    };
    let at = writing.timestamp()?;
    writing.run(
        sql!(
            "INSERT INTO task_model_keeps (task_id, agent_id, model, kept_at) VALUES (?1, ?2, ?3, ?4)
              ON CONFLICT (task_id) DO UPDATE SET agent_id = excluded.agent_id, model = excluded.model,
                kept_at = excluded.kept_at"
        ),
        (&task_id, &agent_id, &model, &at),
    )?;
    content.set("kept", true);
    update_item(writing, &project_id, item_id, &content)?;
    let thread_id = writing.read(|connection| {
        let its =
            "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task' ORDER BY rowid LIMIT 1";
        first(connection, its, [&task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    Ok(Kept {
        thread_id,
        agent_id,
        model,
    })
}

/// Puts the move Auto made again: the task's lead may move to the lighter model at its next step.
pub fn undo(writing: &Writing<'_>, item_id: &str) -> Result<(), ActError> {
    let (project_id, mut content) = move_line(writing, item_id)?;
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
