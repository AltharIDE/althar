//! Althar's tools that only read the record ([`althar_tools`]), each by its key: what an agent is told of its turn, the
//! project's notes, its canvases and its automations, its tasks, a thread and a task's change. What a session is at, which says which tools it
//! may call, is [`session`].

mod automations;
pub mod canvas_input;
mod canvases;
mod others;
pub mod session;
mod tasks;

use std::sync::Arc;

use althar_rt_store::{Lane, ReadError};
use althar_tools::access::{Origin, Turn};
use althar_tools::failure::{Failure, Fault, Says};
use althar_tools::json::quoted;
use althar_tools::registry::{Answer, Call, Handlers};

pub use tasks::Named;

use crate::{Connection, Queries, Reading, project};

/// The tools read here, with what each answers; `says` words what fails under one, and `named` names the agents.
pub fn handlers<A>(queries: &Queries, says: Says, named: &Arc<dyn Named>) -> Handlers<A> {
    let [listed, read, noted, automated, threads, changes] =
        std::array::from_fn(|_| queries.clone());
    let [newest, sought, task] = std::array::from_fn(|_| queries.clone());
    let [leads, team] = std::array::from_fn(|_| named.clone());
    Handlers::default()
        .with("read_turn", |call: Call| async move {
            let turn = call.access.turn.unwrap_or_default();
            Ok(Answer::Text(turn_written(&turn)))
        })
        .with("list_notes", move |call| notes(noted.clone(), call))
        .with("list_automations", move |call| {
            automations::list(automated.clone(), call)
        })
        .with("canvas_list", move |call| {
            canvases::list(listed.clone(), call)
        })
        .with("canvas_read", move |call| {
            canvases::read(read.clone(), call)
        })
        .with("read_thread", move |call| {
            others::read_thread(threads.clone(), says, call)
        })
        .with("read_task_diff", move |call| {
            others::read_task_diff(changes.clone(), says, call)
        })
        .with("list_tasks", move |call| {
            tasks::list_tasks(newest.clone(), says, leads.clone(), call)
        })
        .with("find_tasks", move |call| {
            tasks::find_tasks(sought.clone(), says, call)
        })
        .with("read_task", move |call| {
            tasks::read_task(task.clone(), says, team.clone(), call)
        })
}

/// Runs a read for a tool: nobody waits on its screen for it.
async fn reading<T: Send + 'static>(
    queries: &Queries,
    read: impl FnOnce(&Connection, &Reading) -> Result<T, ReadError> + Send + 'static,
) -> Result<T, ReadError> {
    queries.read(Lane::Background, read).await
}

/// The same, of a read that asks git of the tasks it is of, as their cards do.
async fn reading_cards<T: Send + 'static>(
    queries: &Queries,
    read: impl Fn(&Connection, &Reading) -> Result<T, ReadError> + Send + Sync + 'static,
) -> Result<T, ReadError> {
    queries.read_cards(Lane::Background, read).await
}

/// A read that failed, which has no words but its own.
fn failed(error: &ReadError) -> Failure {
    Failure::Failed(Fault::of("SqlError", &error.to_string()))
}

/// A turn as `JSON.stringify` has it.
fn turn_written(turn: &Turn) -> String {
    let ids = |ids: &[String]| {
        let ids: Vec<String> = ids.iter().map(|id| quoted(id)).collect();
        format!("[{}]", ids.join(","))
    };
    let origin = match turn.origin {
        Origin::Person => "person",
        Origin::News => "news",
        Origin::System => "system",
    };
    format!(
        r#"{{"turnId":{},"origin":"{origin}","byPerson":{},"messages":{},"socketMessages":{}}}"#,
        turn.id.as_deref().map_or("null".to_owned(), quoted),
        turn.by_person,
        ids(&turn.messages),
        ids(&turn.socket_messages)
    )
}

/// The project's notes, oldest first, one a line by their ids (`listNotes`).
async fn notes(queries: Queries, call: Call) -> Result<Answer, Failure> {
    let project = call.access.project_id;
    let read = reading(&queries, move |connection, _| {
        project::notes(connection, &project)
    });
    let notes = match read.await {
        // A project gone meanwhile keeps none.
        Err(ReadError::NotFound { .. }) => Vec::new(),
        read => read.map_err(|error| failed(&error))?,
    };
    let lines: Vec<String> = (notes.iter())
        .map(|note| format!("- {}: {}", note.id, note.body))
        .collect();
    Ok(Answer::Text(if lines.is_empty() {
        "The project has no notes yet.".to_owned()
    } else {
        lines.join("\n")
    }))
}
