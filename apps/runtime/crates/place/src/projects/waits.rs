//! Tasks that wait for others (`waitFor`, packages/runtime/src/workspace/tasks/waits.ts; docs/decisions/scheduling.md): a
//! task names the tasks it waits for, and its plan starts by itself once they have all merged. Plain blockers, by the
//! person's word: no graph planned and run as a whole.

use althar_domain::{AggregateType, TaskState};
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_store::cards::{touch_card, touch_task};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

/// What waiting for a task came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waited {
    /// The task it would wait for: by its slug, or as it was named where there is no such task.
    pub on: String,
    pub came: Came,
}

/// How.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Came {
    /// It waits for it from now on.
    Added,
    /// It did already.
    Waits,
    /// That one merged already: there is nothing to wait for.
    Merged,
    /// It can't, and why.
    Refused(String),
}

struct Named {
    id: String,
    slug: String,
    project_id: String,
    state: String,
    revision: i64,
}

fn named(connection: &Connection, task_id: &str) -> Result<Option<Named>, ReadError> {
    let task = "SELECT id, slug, project_id, state, revision FROM tasks WHERE id = ?1";
    first(connection, task, [task_id], |row| {
        Ok(Named {
            id: row.get(0)?,
            slug: row.get(1)?,
            project_id: row.get(2)?,
            state: row.get(3)?,
            revision: row.get(4)?,
        })
    })
}

/// Whether `on` waits for the task itself, however far along: a cycle would never start.
fn loops(connection: &Connection, on: &str, task_id: &str) -> Result<bool, ReadError> {
    let up = "WITH RECURSIVE up(id) AS (
          SELECT on_task_id FROM task_waits WHERE task_id = ?1
          UNION SELECT w.on_task_id FROM task_waits w JOIN up ON w.task_id = up.id
        )
        SELECT 1 FROM up WHERE id = ?2 LIMIT 1";
    Ok(first(connection, up, [on, task_id], |_| Ok(()))?.is_some())
}

/// The tasks it waits for, by id, in the order they were named.
pub fn blockers_of(connection: &Connection, task_id: &str) -> Result<Vec<String>, ReadError> {
    let on = "SELECT on_task_id FROM task_waits WHERE task_id = ?1 ORDER BY created_at, rowid";
    rows(connection, on, [task_id], |row| row.get(0))
}

fn wait_on(
    writing: &Writing<'_>,
    task: &Named,
    on_id: &str,
    actor_id: &str,
) -> Result<Waited, ActError> {
    let on = writing.read(|connection| named(connection, on_id).map_err(ActError::from))?;
    let Some(on) = on.filter(|on| on.project_id == task.project_id) else {
        return Ok(Waited {
            on: on_id.to_owned(),
            came: Came::Refused("It isn’t a task of this project.".to_owned()),
        });
    };
    let came = |came| {
        Ok(Waited {
            on: on.slug.clone(),
            came,
        })
    };
    if on.id == task.id {
        return came(Came::Refused("A task can’t wait for itself.".to_owned()));
    }
    if on.state == TaskState::Done.as_str() {
        return came(Came::Merged);
    }
    if writing.read(|connection| loops(connection, &on.id, &task.id).map_err(ActError::from))? {
        return came(Came::Refused(format!(
            "{} waits for {} already, so neither would ever start.",
            on.slug, task.slug
        )));
    }
    let had: Option<bool> = writing.read(|connection| {
        let had =
            "SELECT cleared_at IS NULL FROM task_waits WHERE task_id = ?1 AND on_task_id = ?2";
        first(connection, had, [&task.id, &on.id], |row| row.get(0)).map_err(ActError::from)
    })?;
    match had {
        Some(true) => return came(Came::Waits),
        // One that merged and opened again is waited for anew, last of those it was told.
        Some(false) => writing.run(
            sql!("DELETE FROM task_waits WHERE task_id = ?1 AND on_task_id = ?2"),
            [&task.id, &on.id],
        )?,
        None => 0,
    };
    writing.insert(&set!("task_waits";
        "task_id" => task.id.clone(),
        "on_task_id" => on.id.clone(),
        "created_at" => writing.timestamp()?,
    ))?;
    writing.record(&Fact {
        project_id: Some(&task.project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: &task.id,
        revision: task.revision,
        kind: "task.waits_added",
        payload: fields! { "on" => on.id.as_str() },
        actor_id,
        command_id: None,
    })?;
    came(Came::Added)
}

/// Makes a task wait for others, each by id, in the order named. Refused: a task of another project, itself, or one that
/// waits for it already, however far along. One merged already is nothing to wait for. Its card and thread, and the cards of
/// the tasks it names, are read again.
pub fn wait_for(
    writing: &Writing<'_>,
    task_id: &str,
    on: &[String],
    actor_id: &str,
) -> Result<Vec<Waited>, ActError> {
    let task = writing.read(|connection| named(connection, task_id).map_err(ActError::from))?;
    let Some(task) = task else {
        let refused = |on: &String| Waited {
            on: on.clone(),
            came: Came::Refused("There is no such task.".to_owned()),
        };
        return Ok(on.iter().map(refused).collect());
    };
    let waited: Vec<Waited> = (on.iter())
        .map(|on| wait_on(writing, &task, on, actor_id))
        .collect::<Result<_, ActError>>()?;
    if waited.iter().any(|one| one.came == Came::Added) {
        touch_task(writing, &task.id)?;
        let blockers =
            writing.read(|connection| blockers_of(connection, &task.id).map_err(ActError::from))?;
        for blocker in blockers {
            touch_card(writing, &blocker)?;
        }
    }
    Ok(waited)
}

/// Stops a task waiting for another, by its id: whether it waited for it.
pub fn stop_waiting(
    writing: &Writing<'_>,
    task_id: &str,
    on: &str,
    actor_id: &str,
) -> Result<bool, ActError> {
    let task = writing.read(|connection| named(connection, task_id).map_err(ActError::from))?;
    let Some(task) = task else {
        return Ok(false);
    };
    let gone = writing.run(
        sql!("DELETE FROM task_waits WHERE task_id = ?1 AND on_task_id = ?2"),
        [task.id.as_str(), on],
    )?;
    if gone == 0 {
        return Ok(false);
    }
    writing.record(&Fact {
        project_id: Some(&task.project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: &task.id,
        revision: task.revision,
        kind: "task.waits_removed",
        payload: fields! { "on" => on },
        actor_id,
        command_id: None,
    })?;
    touch_task(writing, &task.id)?;
    touch_card(writing, on)?;
    Ok(true)
}
