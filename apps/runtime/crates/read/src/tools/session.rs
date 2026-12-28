//! What a session of an agent's is at as it calls Althar's tools: its live turn (`turn`,
//! packages/runtime/src/connections/errands/errands.ts), and what the guards of its role's tools ask of it, each area's
//! read (packages/runtime/src: workflow/reviews/reviews.ts, coordinator/helpers.ts, coordinator/coordinator.ts,
//! workflow/tasks/computerChats.ts).

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_tools::access::{Access, Origin, Turn};
use althar_tools::catalog::Role;
use althar_tools::guards::{Situation, Untold};
use rusqlite::Connection;
use serde_json::Value;

use crate::Reading;
use crate::json::parse;

/// The turn a session is in: the last delivered to it, with whose messages began it.
pub fn turn(connection: &Connection, access: &Access) -> Result<Turn, ReadError> {
    let live = first(
        connection,
        "SELECT id, origin FROM turn_deliveries WHERE provider_session_id = ?1
          AND project_id = ?2 AND thread_id = ?3 AND state = 'delivered'
        ORDER BY requested_at DESC, rowid DESC LIMIT 1",
        [&access.session_id, &access.project_id, &access.thread_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let Some((id, origin)) = live else {
        return Ok(Turn::default());
    };
    let sent = |by: &str| {
        let sql = format!(
            "SELECT i.id FROM turn_delivery_inputs di JOIN user_inputs i ON i.id = di.user_input_id
        JOIN actors a ON a.id = i.author_actor_id WHERE di.delivery_id = ?1
          AND i.sender_kind IN ({by}) AND a.kind = 'person'"
        );
        rows(connection, &sql, [&id], |row| row.get::<_, String>(0))
    };
    let messages = sent("'window', 'paired_device'")?;
    let socket_messages = sent("'socket'")?;
    let origin = match origin.as_str() {
        "person" => Origin::Person,
        "news" => Origin::News,
        _ => Origin::System,
    };
    Ok(Turn {
        by_person: origin == Origin::Person && !messages.is_empty(),
        id: Some(id),
        origin,
        messages,
        socket_messages,
    })
}

/// What its role's guards ask of a session.
pub fn situation(
    connection: &Connection,
    reading: &Reading,
    access: &Access,
) -> Result<Situation, ReadError> {
    let place = first(
        connection,
        "SELECT p.id FROM projects p WHERE p.kind = 'computer' AND p.device_id = ?1",
        [&reading.instance.device_id],
        |row| row.get::<_, String>(0),
    )?;
    let mut at = Situation {
        no_project: place.is_some_and(|place| place == access.project_id),
        ..Situation::default()
    };
    if access.role != Role::Lead {
        return Ok(at);
    }
    let task = access.task_id.as_deref();
    at.helper = first(
        connection,
        "SELECT name FROM helpers WHERE thread_id = ?1",
        [&access.thread_id],
        |_| Ok(()),
    )?
    .is_some();
    if let Some(task) = task {
        at.helpers_at_work = rows(
            connection,
            "SELECT name FROM helpers WHERE task_id = ?1 AND state = 'working' ORDER BY started_at",
            [task],
            |row| row.get(0),
        )?;
    }
    at.outside_review = outside_review(connection, task.unwrap_or_default()).map_err(|_| Untold);
    at.not_a_quick_task = not_quick(connection, task.unwrap_or_default()).map_err(|_| Untold);
    Ok(at)
}

/// Whether a task only reads a pull request from outside the team: with no work of its own, and no word yet to run it.
fn outside_review(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let kept = first(
        connection,
        "SELECT snapshot FROM external_links WHERE task_id = ?1 AND kind = 'review' AND connection_id IS NOT NULL
      ORDER BY created_at LIMIT 1",
        [task_id],
        |row| row.get::<_, String>(0),
    )?;
    let outside = kept.is_some_and(|kept| {
        let kept = parse(&kept);
        reads(&kept) && kept["outside"] == true
    });
    if !outside {
        return Ok(false);
    }
    let held = first(
        connection,
        "SELECT (SELECT count(*) FROM folders WHERE task_id = ?1 AND access = 'write' AND state = 'ready') AS own,
                    (SELECT trust FROM folders WHERE task_id = ?1 AND access = 'read' ORDER BY created_at LIMIT 1) AS trust",
        [task_id],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    Ok(held.is_none_or(|(own, trust)| own == 0 && trust.is_none()))
}

/// Whether a pull request under review reads as one is kept (`Reviewed`,
/// packages/runtime/src/connections/codeHosts/reviewing.ts): one that doesn't is no review to the TypeScript.
fn reads(kept: &Value) -> bool {
    let text = Value::is_string;
    let whole = |value: &Value| value.as_f64().is_some_and(|number| number.fract() == 0.0);
    let path = |value: &Value| (value.as_array()).is_some_and(|parts| parts.iter().all(text));
    let or_null = |value: &Value, holds: &dyn Fn(&Value) -> bool| match value {
        Value::Null => true,
        value => holds(value),
    };
    // Left out it may be, but there it has to be of its kind.
    let left_out = |name: &str, holds: &dyn Fn(&Value) -> bool| kept.get(name).is_none_or(holds);
    let there = |name: &str| kept.get(name).is_some();
    path(&kept["repository"])
        && whole(&kept["number"])
        && ["url", "title", "author", "head", "base", "baseCommit"]
            .iter()
            .all(|name| text(&kept[*name]))
        && kept["member"].is_boolean()
        && kept["outside"].is_boolean()
        && there("fork")
        && or_null(&kept["fork"], &path)
        && left_out("merged", &Value::is_boolean)
        && left_out("since", &text)
        && ["additions", "deletions", "changedFiles"]
            .iter()
            .all(|name| there(name) && or_null(&kept[*name], &whole))
        && ["noun", "short", "prefix"]
            .iter()
            .all(|name| text(&kept["words"][*name]))
}

/// Why a task's lead may not make it a change; none where it may (`notQuick`, coordinator.ts): a quick task, or one planned,
/// made a change before or with a pull request, which is given its review and its ending in place.
fn not_quick(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let task = first(
        connection,
        "SELECT (coalesce((SELECT json_extract(qp.parameters, '$.here') = 1
              AND coalesce(json_extract(qp.parameters, '$.end'), '') NOT IN ('draft', 'ready', 'none')
            FROM task_plans qp WHERE qp.task_id = k.id AND qp.state IN ('proposed', 'accepted') ORDER BY qp.proposed_at DESC LIMIT 1), 0) = 1
            AND NOT EXISTS (SELECT 1 FROM external_links ql WHERE ql.task_id = k.id AND ql.kind = 'change')) AS quick,
          EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review') AS reviews
        FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1",
        [task_id],
        |row| Ok((row.get::<_, bool>(0)?, row.get::<_, bool>(1)?)),
    )?;
    Ok(match task {
        None => Some("Only the lead of one of the project’s tasks makes its task a change."),
        Some((false, true)) => Some(
            "This task reviews someone else’s pull request: it has no work of its own to make a change of. To fix what it found here, add_part takes a worktree for it.",
        ),
        Some(_) => None,
    }
    .map(str::to_owned))
}
