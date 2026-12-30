//! What the person says of a task (packages/runtime/src/workflow/tasks/tasks.ts): another title, that they had it open,
//! that it waits for later, and how they settled a card with one press.

use althar_domain::kinds;
use althar_kit::errors::{ErrorCode, TaskRefusal};
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, set, sql};
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::replied::replied_at;
use althar_rt_store::task_title::retitle_task;

/// Gives a task another title (`rename`): its slug, its branch and its worktree's folder were made from the first one and
/// other things find them by it, so only the title changes. Each open pull request Althar opened for it follows, which
/// takes its host: one that would isn't renamed yet.
pub fn rename(
    writing: &Writing<'_>,
    envelope: &Envelope,
    task_id: &str,
    title: &str,
) -> Result<(), ActError> {
    let renamed = retitle_task(writing, envelope, task_id, title)?;
    let follows = writing.read(|connection| {
        first(
            connection,
            "SELECT 1 FROM external_links WHERE task_id = ?1 AND kind = 'change' AND connection_id IS NOT NULL
          AND coalesce(json_extract(snapshot, '$.state'), 'open') = 'open' AND coalesce(json_extract(snapshot, '$.attached'), 0) = 0",
            [task_id],
            |_| Ok(()),
        )
        .map_err(ActError::from)
    })?;
    if renamed && follows.is_some() {
        return Err(ActError::owed(
            "the pull request that takes the task's title",
        ));
    }
    Ok(())
}

/// The person has the task open (`see`). A reply they hadn't seen kept it in Needs you: seen, its card is read again.
pub fn see(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    let replied = writing.read(|connection| {
        first(
            connection,
            "SELECT id FROM tasks WHERE id = ?1",
            [task_id],
            |_| Ok(()),
        )?
        .ok_or_else(|| ActError::not_found("task", task_id))?;
        Ok::<_, ActError>(replied_at(connection, task_id)?)
    })?;
    writing.run(
        sql!("UPDATE tasks SET seen_at = ?1 WHERE id = ?2"),
        (at, task_id),
    )?;
    if replied.is_some() {
        touch_card(writing, task_id)?;
    }
    Ok(())
}

/// The card a press settled: whose it is, when the person last had it open, and when it came in.
struct Pressed {
    task_id: String,
    project_id: String,
    seen_at: Option<String>,
    since: Option<String>,
}

/// Notes a card settled with one press, and whether it was unopened since it came in (`pressed`). Nothing where it names
/// no task there is.
pub fn pressed(
    writing: &Writing<'_>,
    task_id: Option<&str>,
    attention_id: Option<&str>,
    action: &str,
) -> Result<(), ActError> {
    // The card came in when its call did, or else when its lead last ended a turn or its run ended, whichever came last.
    let (sql, id) = match attention_id {
        None => (
            "SELECT k.id AS task_id, k.project_id, k.seen_at,
                    max(coalesce((SELECT max(ended_at) FROM runs WHERE task_id = k.id), ''),
                      coalesce((SELECT max(d.ended_at) FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id WHERE h.task_id = k.id), '')) AS since
                  FROM tasks k WHERE k.id = ?1",
            task_id.unwrap_or(""),
        ),
        Some(id) => (
            "SELECT k.id AS task_id, k.project_id, k.seen_at, x.created_at AS since
                  FROM attention_requests x JOIN tasks k ON k.id = x.task_id WHERE x.id = ?1",
            id,
        ),
    };
    let card = writing.read(|connection| {
        let read = first(connection, sql, [id], |row| {
            Ok(Pressed {
                task_id: row.get(0)?,
                project_id: row.get(1)?,
                seen_at: row.get(2)?,
                since: row.get(3)?,
            })
        });
        read.map_err(ActError::from)
    })?;
    let Some(card) = card else {
        return Ok(());
    };
    let since = card.since.filter(|since| !since.is_empty());
    let unopened = match (&card.seen_at, &since) {
        (None, _) => true,
        (Some(seen), Some(since)) => seen < since,
        (Some(_), None) => false,
    };
    writing.insert(&set!("one_press_settles";
        "id" => writing.id::<kinds::OnePress>()?,
        "project_id" => card.project_id,
        "task_id" => card.task_id,
        "action" => action.to_owned(),
        "unopened" => i64::from(unopened),
        "pressed_at" => writing.timestamp()?,
    ))?;
    Ok(())
}

/// A task as it is kept for later: whose it is, where it stands, when it was kept, and whether its pull request is open.
struct Keeping {
    project_id: String,
    state: String,
    kept_at: Option<String>,
    pull_open: bool,
}

/// The person keeps a finished task for later (`keep`): out of Needs you as it is, until they write to it or settle it.
/// Nothing for one not open, or kept already; refused while a pull request of its own is open, which waits on them there.
/// Whether it is kept now.
pub fn keep(writing: &Writing<'_>, envelope: &Envelope, task_id: &str) -> Result<bool, ActError> {
    let at = writing.timestamp()?;
    let task = writing.read(|connection| {
        let read = first(
            connection,
            // Any kind keeps, a prototype or a chat ending on its branch included, commits held for Ship too (they stay held,
            // and Ship is there when it is opened).
            "SELECT k.project_id, k.state, k.kept_at,
            EXISTS (SELECT 1 FROM external_links kl WHERE kl.task_id = k.id AND kl.kind = 'change'
      AND coalesce(kl.state, 'open') = 'open') AS open
          FROM tasks k WHERE k.id = ?1",
            [task_id],
            |row| {
                Ok(Keeping {
                    project_id: row.get(0)?,
                    state: row.get(1)?,
                    kept_at: row.get(2)?,
                    pull_open: row.get(3)?,
                })
            },
        );
        read.map_err(ActError::from)
    })?;
    let Some(task) = task.filter(|task| task.state == "open" && task.kept_at.is_none()) else {
        return Ok(false);
    };
    if task.pull_open {
        return Err(ErrorCode::TaskRefused {
            why: TaskRefusal::PullOpen,
        }
        .into());
    }
    let revision = writing.change(task_id, &set!("tasks"; "kept_at" => at))?;
    writing.record(&Fact {
        project_id: Some(&task.project_id),
        aggregate_type: althar_domain::AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.kept",
        payload: Json::Fields(Vec::new()),
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    })?;
    touch_card(writing, task_id)?;
    Ok(true)
}
