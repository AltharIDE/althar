//! A task put on Scratch, or on the board, on the person's word (`Shelves`, packages/runtime/src/workflow/tasks/shelves.ts;
//! `shelve`, workspace/tasks/scratch.ts). An aside whose lead waited only to be made a task carries on by itself
//! ([`crate::runs`]): what it waits for is read, the task moved and its going on owed in one transaction, so neither a press as
//! it asks nor a restart loses it. One that asks the person something else still waits for their answer.

use althar_domain::AggregateType;
use althar_kit::errors::TaskRefusal;
use althar_kit::js::patterns;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_store::cards::{left_asides, touch_task};
use althar_rt_store::follow_ups::{AsideMade, End};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::{Course, cause_of, refused};

patterns! {
    /// The button named in the one question a call from before calls said so asks.
    NAMES_THE_BUTTON = any_case(r"\bmake (it|this) a task\b");
}

impl Course {
    /// Puts a task on Scratch, or on the board where `on_scratch` isn't set. An aside made a task is work now: its copy,
    /// never set up as an aside, is set up behind, before its next turn.
    pub async fn shelve(
        &self,
        said: Envelope,
        task_id: &str,
        on_scratch: bool,
    ) -> Result<(), ActError> {
        let (id, follow_ups) = (task_id.to_owned(), self.follow_ups.clone());
        let shelving = (self.ledger).write(Some(cause_of(&said)), move |writing| {
            let waits = match on_scratch {
                true => None,
                false => writing.read(|connection| waits_to_be_task(connection, &id))?,
            };
            shelve(writing, &id, on_scratch, &said.actor_id)?;
            let Some(call) = waits else {
                return Ok(None);
            };
            let made = End::AsideMade(AsideMade {
                thread_id: call.thread,
                command_id: said.command_id,
                attention_id: call.id,
            });
            let owed = follow_ups.owe(writing, &call.project, made.clone())?;
            Ok::<_, ActError>(Some((owed, made)))
        });
        if let Some((owed, made)) = shelving.await? {
            self.follow_ups.release(owed);
            if let End::AsideMade(made) = made {
                self.live.tell(LiveEvent::AsideMade(made));
            }
        }
        if !on_scratch {
            self.setups.begin(task_id);
        }
        Ok(())
    }
}

/// Puts a task on Scratch, or on the board (`shelve`). A chat with no project, in this computer's place, is refused the
/// board: there is none.
pub fn shelve(
    writing: &Writing<'_>,
    task_id: &str,
    on_scratch: bool,
    actor_id: &str,
) -> Result<(), ActError> {
    let task: Option<(String, Option<String>, String)> = writing.read(|connection| {
        let task = "SELECT k.project_id, k.shelf, p.kind FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ?1";
        let row = |row: &althar_record::rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
        first(connection, task, [task_id], row).map_err(ActError::from)
    })?;
    let (project_id, was, kind) = task.ok_or_else(|| ActError::not_found("task", task_id))?;
    let shelf = on_scratch.then(|| "scratch".to_owned());
    if was == shelf {
        return Ok(());
    }
    if kind == "computer" && !on_scratch {
        return Err(refused(TaskRefusal::NoBoard));
    }
    let revision = writing.change(task_id, &set!("tasks"; "shelf" => shelf.clone()))?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.shelved",
        payload: fields! { "shelf" => shelf.map_or(Json::Null, Json::from) },
        actor_id,
        command_id: None,
    })?;
    // Off Scratch, the coordinator's conversation says so where its asides sat.
    if was.as_deref() == Some("scratch") && !on_scratch {
        left_asides(writing, &project_id, task_id)?;
    }
    touch_task(writing, task_id)
}

/// Whether a call asks the person only to make its aside a task (`asksToBeTask`, workflow/runs/toBeTask.ts). Each is kept
/// saying so or not; one from before that was is told by naming the button in the one question it asks.
pub(crate) fn asks_to_be_task(payload: &str) -> bool {
    let Ok(call) = Json::parse(payload) else {
        return false;
    };
    if call.text_of("why") != Some("waiting_on_person") {
        return false;
    }
    match call.get("toBeTask") {
        Some(Json::Bool(says)) => *says,
        _ => {
            let detail = call.text_of("detail").unwrap_or_default();
            NAMES_THE_BUTTON.test(detail) && detail.split('?').count() <= 2
        }
    }
}

/// What an aside's lead has waiting only to be made a task.
pub(crate) struct WaitsToBeTask {
    pub project: String,
    pub thread: String,
    /// Its open call; none where it said so between steps.
    pub id: Option<String>,
}

/// The open calls that ask only that, of tasks off Scratch: every task's, or one's (`callsToBeTask`).
pub(crate) fn asides_made(
    connection: &Connection,
    task_id: Option<&str>,
) -> Result<Vec<WaitsToBeTask>, ReadError> {
    let open = "SELECT q.project_id, t.id, q.id, q.payload FROM attention_requests q JOIN tasks k ON k.id = q.task_id
        JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE q.kind = 'stuck' AND q.state = 'open' AND k.state = 'open' AND k.shelf IS NOT 'scratch'
          AND (?1 IS NULL OR k.id = ?1)";
    let open: Vec<(WaitsToBeTask, String)> = rows(connection, open, [task_id], |row| {
        let call = WaitsToBeTask {
            project: row.get(0)?,
            thread: row.get(1)?,
            id: row.get(2)?,
        };
        Ok((call, row.get(3)?))
    })?;
    let asks = |(call, payload): (WaitsToBeTask, String)| asks_to_be_task(&payload).then_some(call);
    Ok(open.into_iter().filter_map(asks).collect())
}

/// What an aside's lead has waiting only to be made a task (`waitOf`): its open call, where that is what it asks; else,
/// between steps, that it said so, with no turn, words of the person's or move on or off Scratch since.
fn waits_to_be_task(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<WaitsToBeTask>, ActError> {
    let aside = "SELECT t.id, k.project_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE k.id = ?1 AND k.shelf = 'scratch' AND k.state = 'open'";
    let aside: Option<(String, String)> = first(connection, aside, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let Some((thread, project)) = aside else {
        return Ok(None);
    };
    let open = "SELECT id, payload FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'";
    let open: Vec<(String, String)> = rows(connection, open, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let waits = |id| WaitsToBeTask {
        project,
        thread: thread.clone(),
        id,
    };
    if !open.is_empty() {
        let mut open = open.into_iter();
        let asks = open.find(|(_, payload)| asks_to_be_task(payload));
        return Ok(asks.map(|(id, _)| waits(Some(id))));
    }
    let said: Option<()> = first(
        connection,
        "SELECT e.sequence FROM record_events e
          WHERE e.aggregate_type = 'task' AND e.aggregate_id = ?1 AND e.type = 'task.waits_to_be_task'
            AND NOT EXISTS (SELECT 1 FROM record_events s WHERE s.aggregate_type = 'task' AND s.aggregate_id = ?1
              AND s.type = 'task.shelved' AND s.sequence > e.sequence)
            AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = ?2 AND d.requested_at > e.occurred_at)
            AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.thread_id = ?2 AND u.sender_kind <> 'internal'
              AND u.accepted_at > e.occurred_at)
          ORDER BY e.sequence DESC LIMIT 1",
        [task_id, &thread],
        |_| Ok(()),
    )?;
    Ok(said.map(|()| waits(None)))
}
