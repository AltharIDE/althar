//! A task put on Scratch, or on the board, on the person's word (`Shelves`, packages/runtime/src/workflow/tasks/shelves.ts;
//! `shelve`, workspace/tasks/scratch.ts). An aside whose lead waited only to be made a task carries on by itself as it goes
//! on the board, which takes its session: such a one isn't moved yet, so its lead isn't left waiting for what was done.

use althar_domain::AggregateType;
use althar_kit::errors::TaskRefusal;
use althar_kit::js::patterns;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_store::cards::{left_asides, touch_task};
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
        let id = task_id.to_owned();
        self.ledger
            .write(Some(cause_of(&said)), move |writing| {
                if !on_scratch && writing.read(|connection| waits_to_be_task(connection, &id))? {
                    return Err(ActError::owed("telling an aside’s lead it is a task now"));
                }
                shelve(writing, &id, on_scratch, &said.actor_id)
            })
            .await?;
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

/// Whether an aside's lead waits only to be made a task (`waitOf`): by its open call, where that is what it asks; else,
/// between steps, that it said so, with no turn, words of the person's or move on or off Scratch since.
fn waits_to_be_task(connection: &Connection, task_id: &str) -> Result<bool, ActError> {
    let aside = "SELECT t.id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE k.id = ?1 AND k.shelf = 'scratch' AND k.state = 'open'";
    let thread_id: Option<String> = first(connection, aside, [task_id], |row| row.get(0))?;
    let Some(thread_id) = thread_id else {
        return Ok(false);
    };
    let open = "SELECT payload FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'";
    let open: Vec<String> = rows(connection, open, [task_id], |row| row.get(0))?;
    if !open.is_empty() {
        return Ok(open.iter().any(|payload| asks_to_be_task(payload)));
    }
    let said = first(
        connection,
        "SELECT e.sequence FROM record_events e
          WHERE e.aggregate_type = 'task' AND e.aggregate_id = ?1 AND e.type = 'task.waits_to_be_task'
            AND NOT EXISTS (SELECT 1 FROM record_events s WHERE s.aggregate_type = 'task' AND s.aggregate_id = ?1
              AND s.type = 'task.shelved' AND s.sequence > e.sequence)
            AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = ?2 AND d.requested_at > e.occurred_at)
            AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.thread_id = ?2 AND u.sender_kind <> 'internal'
              AND u.accepted_at > e.occurred_at)
          ORDER BY e.sequence DESC LIMIT 1",
        [task_id, &thread_id],
        |_| Ok(()),
    );
    said.map(|said| said.is_some())
        .map_err(|error: ReadError| error.into())
}
