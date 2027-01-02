//! What stopped a task with no agent on it, for its card (`stopped`, packages/runtime/src/read/queries/standing.ts, and
//! packages/runtime/src/workflow/tasks/stopSaid.ts): the person, Althar, or nothing says; when; and, where stop_task
//! recorded it, by whom, why, and the task its work went on in.

use althar_kit::js::trim;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::facts::Facts;
use crate::json::{is_true, parse, text};

/// The task, as far as its stop is told by it.
pub struct Stopped<'a> {
    pub task_id: &'a str,
    pub thread_id: &'a str,
    pub parent_id: Option<&'a str>,
    pub run_state: Option<&'a str>,
    pub run_at: Option<&'a str>,
    pub first_session: Option<&'a str>,
    pub created_at: &'a str,
}

/// A run suspended: when its latest attempt ended, and who suspended it, by the fact that says so.
#[derive(Default)]
struct Suspended {
    ended_at: Option<String>,
    actor_id: Option<String>,
    sequence: Option<i64>,
    kind: Option<String>,
}

fn suspended_of(connection: &Connection, task_id: &str) -> Result<Suspended, ReadError> {
    let found = first(
        connection,
        "SELECT
        (SELECT a.ended_at FROM run_attempts a WHERE a.run_id = r.id ORDER BY a.attempt_number DESC LIMIT 1) AS ended_at,
        e.actor_id, e.sequence, (SELECT kind FROM actors WHERE id = e.actor_id) AS kind
      FROM runs r LEFT JOIN record_events e ON e.sequence = (
        SELECT sequence FROM record_events WHERE aggregate_type = 'run' AND aggregate_id = r.id AND type = 'run.suspended'
        ORDER BY sequence DESC LIMIT 1)
      WHERE r.task_id = ?1 ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1",
        [task_id],
        |row| {
            Ok(Suspended {
                ended_at: row.get(0)?,
                actor_id: row.get(1)?,
                sequence: row.get(2)?,
                kind: row.get(3)?,
            })
        },
    )?;
    Ok(found.unwrap_or_default())
}

/// A task as a stopped card names it: its title and its thread.
fn named_task(connection: &Connection, task_id: &str) -> Result<Option<Value>, ReadError> {
    first(
        connection,
        "SELECT k.title, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1",
        [task_id],
        |row| {
            Ok(json!({ "title": row.get::<_, String>(0)?, "threadId": row.get::<_, String>(1)? }))
        },
    )
}

/// Who stopped it, why, and where its work went on: its stops since its run was suspended, those said again on a task stopped
/// already included: who from the latest, a reason or a fold from the latest that says one.
fn stop_said(
    connection: &Connection,
    stopped: &Stopped<'_>,
    since: Option<i64>,
    card: &mut Map<String, Value>,
) -> Result<(), ReadError> {
    let Some(since) = since else {
        return Ok(());
    };
    let stops: Vec<String> = rows(
        connection,
        "SELECT payload FROM record_events
      WHERE aggregate_type = 'task' AND aggregate_id = ?1 AND type IN ('task.moved', 'task.moved_on_word')
        AND json_extract(payload, '$.move') = 'stop' AND sequence > ?2
      ORDER BY sequence",
        (stopped.task_id, since),
        |row| row.get(0),
    )?;
    let stops: Vec<Value> = stops.iter().map(|payload| parse(payload)).collect();
    let last = |key: &str| {
        let found = stops.iter().rev().map(|stop| text(stop, key));
        found
            .into_iter()
            .find(|said| !said.is_empty())
            .unwrap_or_default()
    };
    let stop = stops.iter().rev().find(|stop| !is_true(stop, "noted"));
    let by = |key: &str| stop.map_or("", |stop| text(stop, key));
    let role = by("by");
    if role == "lead" || role == "coordinator" {
        card.insert("who".to_owned(), role.into());
    }
    if role == "lead" {
        let from = Some(by("from"))
            .filter(|from| !from.is_empty())
            .or(stopped.parent_id);
        if let Some(lead) = from
            .map(|from| named_task(connection, from))
            .transpose()?
            .flatten()
        {
            card.insert("lead".to_owned(), lead);
        }
    }
    let why = trim(last("why"));
    if !why.is_empty() {
        card.insert("why".to_owned(), why.into());
    }
    if let Some(into) = named_task(connection, last("into"))? {
        card.insert("into".to_owned(), into);
    }
    Ok(())
}

/// What the card says of the stop.
pub fn stopped(facts: &Facts<'_>, task: &Stopped<'_>) -> Result<Value, ReadError> {
    let (connection, instance) = (facts.connection, facts.instance);
    // Suspended, its run stopped when its latest attempt ended: what stopped it is the turn that attempt ended in, not one its
    // lead was sent after without the run carried on. Who suspended it is on record: Althar, as an automation's run out of
    // time, or the coordinator, is no one's call.
    let suspended = match task.run_state {
        Some("suspended") => suspended_of(connection, task.task_id)?,
        _ => Suspended::default(),
    };
    let mut card = Map::new();
    let althar = |actor: Option<&str>| {
        actor.is_some_and(|actor| actor == instance.system_id || actor == instance.coordinator_id)
    };
    let until = suspended.ended_at.as_deref();
    if althar(suspended.actor_id.as_deref()) {
        card.insert("by".to_owned(), "althar".into());
        card.insert("at".to_owned(), until.or(task.run_at).into());
        stop_said(connection, task, suspended.sequence, &mut card)?;
        return Ok(card.into());
    }
    let turn: Option<(String, String, Option<String>)> = first(
        connection,
        "SELECT state, requested_at AS startedAt, ended_at AS endedAt FROM turn_deliveries
                WHERE thread_id = ?1 AND (?2 IS NULL OR requested_at <= ?2)
                ORDER BY requested_at DESC, rowid DESC LIMIT 1",
        (task.thread_id, until),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let run_ended: Option<Option<String>> = first(
        connection,
        "SELECT ended_at AS endedAt FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task.task_id],
        |row| row.get(0),
    )?;
    let run_ended = run_ended.flatten();
    let at = until
        .or_else(|| turn.as_ref().and_then(|(_, _, ended)| ended.as_deref()))
        .or(run_ended.as_deref())
        .or(task.run_at)
        .or(task.first_session)
        .unwrap_or(task.created_at);
    let by = match &turn {
        Some((state, started, ended)) if state == "interrupted" => {
            // Interrupted in a turn in which the person refused a call: they declined it; else they interrupted.
            let refused = first(
                connection,
                "SELECT d.id FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
                  JOIN provider_sessions s ON s.id = r.provider_session_id
                WHERE s.thread_id = ?1 AND d.outcome = 'reject'
                  AND d.decided_by_actor_id NOT IN (?2, ?3)
                  AND d.decided_at >= ?4 AND d.decided_at <= ?5
                LIMIT 1",
                (
                    task.thread_id,
                    &instance.system_id,
                    &instance.coordinator_id,
                    started,
                    ended.as_deref().unwrap_or(at),
                ),
                |_| Ok(()),
            )?;
            Some(if refused.is_some() {
                "declined"
            } else {
                "interrupted"
            })
        }
        _ => run_ended.is_some().then_some("althar"),
    };
    card.insert("by".to_owned(), by.into());
    card.insert("at".to_owned(), at.into());
    // The person's own Stop, on its card or in its menu; a reason or a fold said after it, by whoever said it.
    if suspended.kind.as_deref() == Some("person") {
        card.insert("who".to_owned(), "person".into());
    }
    stop_said(connection, task, suspended.sequence, &mut card)?;
    Ok(card.into())
}
