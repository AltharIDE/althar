//! The coordinator's card asking the person to stop, hold, restart or settle a task (`answer`, packages/runtime/src/
//! coordinator/taskActions.ts), as they answer it. So far their no: their yes makes the move, which the tools that make
//! such moves bring with them.

use althar_domain::{AggregateType, ThreadItemKind};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields};
use althar_rt_store::items::{Content, update_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

/// The task it asks about, where its project still has it: its revision, and whether it can be moved.
fn task_of(
    connection: &Connection,
    project_id: &str,
    task_id: &str,
) -> Result<(i64, bool), ReadError> {
    let task = first(
        connection,
        "SELECT k.revision, k.project_id = ?2 AND EXISTS (SELECT 1 FROM threads t WHERE t.task_id = k.id AND t.kind = 'task')
          FROM tasks k WHERE k.id = ?1",
        [task_id, project_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(task.unwrap_or((1, false)))
}

/// Takes the person's answer to a card. One gone, or answered already, takes no other.
pub fn answer(
    writing: &Writing<'_>,
    item_id: &str,
    yes: bool,
    actor_id: &str,
) -> Result<(), ActError> {
    let item: Option<(String, String)> = writing.read(|connection| {
        let asks =
            "SELECT project_id, content FROM thread_items WHERE id = ?1 AND kind = 'task_ask'";
        let of = |row: &althar_record::rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
        first(connection, asks, [item_id], of).map_err(ActError::from)
    })?;
    let Some((project_id, content)) = item else {
        return Ok(());
    };
    let unread = || ReadError::unreadable("the card", format!("asking of a task ({item_id})"));
    let mut card = Content::read(ThreadItemKind::TaskAsk, &content).ok_or_else(unread)?;
    // Answered already, a second press is the first.
    if card.text_of("state") != Some("open") {
        return Ok(());
    }
    let task_id = card.text_of("taskId").ok_or_else(unread)?.to_owned();
    let asked = card.text_of("move").ok_or_else(unread)?.to_owned();
    let (revision, there) = writing
        .read(|connection| task_of(connection, &project_id, &task_id).map_err(ActError::from))?;
    if yes && there {
        return Err(ActError::owed("a task moved from the coordinator’s card"));
    }
    card.set("state", "declined");
    card.set("said", Json::Null);
    update_item(writing, &project_id, item_id, &card)?;
    // Kept for the coordinator to hear at its next turn.
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: &task_id,
        revision,
        kind: "task.ask_answered",
        payload: fields! { "move" => asked, "state" => "declined", "said" => Json::Null },
        actor_id,
        command_id: None,
    })?;
    Ok(())
}
