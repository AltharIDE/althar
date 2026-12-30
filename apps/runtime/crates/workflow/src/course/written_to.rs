//! The person writes to a task (`writtenTo` and `bringBack`, packages/runtime/src/workflow/tasks/tasks.ts): it is brought
//! back, then what they said is kept.

use std::future::Future;

use althar_domain::{AggregateType, TaskState};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::tasks::move_task;
use althar_record::{Cause, Fact, Writing, set, sql};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::Course;

/// A task as the person writes to it.
struct Written {
    project_id: String,
    state: String,
    kept_at: Option<String>,
    review: bool,
    /// A chat with no project, in this computer's place.
    chat: bool,
}

fn written(connection: &Connection, task_id: &str) -> Result<Option<Written>, ReadError> {
    let sql = "SELECT k.project_id, k.state, k.kept_at,
          EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review'),
          k.shelf IS NOT NULL AND k.shelf = 'scratch' AND p.kind = 'computer'
        FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ?1";
    first(connection, sql, [task_id], |row| {
        Ok(Written {
            project_id: row.get(0)?,
            state: row.get(1)?,
            kept_at: row.get(2)?,
            review: row.get(3)?,
            chat: row.get(4)?,
        })
    })
}

/// A task kept for later is no longer, so what its lead does next ends in Needs you.
///
/// A review posted has no round to open again, as any other settled task has: it opens here, and what its lead drafts or
/// says next waits on the person, in Needs you. So does a chat with no project that was put away once it was quiet: it is
/// back among the person's chats as they write to it.
fn bring_back(writing: &Writing<'_>, person_id: &str, task_id: &str) -> Result<(), ActError> {
    let task = writing.read(|connection| written(connection, task_id).map_err(ActError::from))?;
    let Some(task) = task else {
        return Ok(());
    };
    if task.state == TaskState::Done.as_str() && (task.review || task.chat) {
        let to = Move {
            to: TaskState::Open,
            set: set!("tasks"; "settled_at" => None::<String>, "kept_at" => None::<String>),
            by: "Tasks.bringBack",
        };
        let revision = move_task(writing, task_id, to)?;
        writing.record(&Fact {
            project_id: Some(&task.project_id),
            aggregate_type: AggregateType::Task,
            aggregate_id: task_id,
            revision,
            kind: "task.reopened",
            payload: Json::Fields(Vec::new()),
            actor_id: person_id,
            command_id: None,
        })?;
    } else if task.kept_at.is_some() {
        let back = sql!("UPDATE tasks SET kept_at = NULL WHERE id = ?1");
        writing.run(back, [task_id])?;
    } else {
        return Ok(());
    }
    touch_card(writing, task_id)
}

impl Course {
    /// Brings a task back as the person writes to it, then does `send`, which keeps what they said. A chat with no project
    /// does both in its turn, so it is never put away between, nor its agent stopped after, for being quiet.
    pub async fn written_to<T, E: From<ActError>>(
        &self,
        task_id: &str,
        send: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let id = task_id.to_owned();
        let read = self.queries.read(Lane::Interactive, move |connection, _| {
            Ok(written(connection, &id)?.is_some_and(|task| task.chat))
        });
        let chat = read.await.map_err(ActError::from)?;
        let both = async {
            let (person, id) = (self.instance.person_id.clone(), task_id.to_owned());
            let cause = Cause {
                actor_id: person.clone(),
                command_id: None,
            };
            let back = self.ledger.write(Some(cause), move |writing| {
                bring_back(writing, &person, &id)
            });
            back.await?;
            send.await
        };
        if chat {
            self.turns.with_lock(task_id, both).await
        } else {
            both.await
        }
    }
}
