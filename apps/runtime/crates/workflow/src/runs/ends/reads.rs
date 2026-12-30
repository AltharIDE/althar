//! What the record says of a turn or a session that ended, as what follows it reads it.

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::super::record::current_run;

/// How many of a thread's turns in a row may end having done nothing before its agent isn't told to carry on any more.
pub const BLANKS: usize = 3;

/// A settled task, with its project.
pub struct SettledTask {
    pub id: String,
    pub project_id: String,
}

fn settled_task(
    row: &althar_record::rusqlite::Row<'_>,
) -> althar_record::rusqlite::Result<SettledTask> {
    Ok(SettledTask {
        id: row.get(0)?,
        project_id: row.get(1)?,
    })
}

/// The task whose lead's turn was under way as it settled; none for any other turn.
pub fn settled_since(
    connection: &Connection,
    thread_id: &str,
    turn_id: &str,
) -> Result<Option<SettledTask>, ReadError> {
    first(
        connection,
        "SELECT k.id, k.project_id FROM threads t JOIN tasks k ON k.id = t.task_id
              JOIN turn_deliveries d ON d.id = ?2
              WHERE t.id = ?1 AND t.kind = 'task' AND k.state IN ('done', 'abandoned')
                AND d.requested_at <= k.settled_at",
        [thread_id, turn_id],
        settled_task,
    )
}

/// The task of a thread's lead where it is done and no run of it is under way.
pub fn settled_now(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<SettledTask>, ReadError> {
    let task = first(
        connection,
        "SELECT k.id, k.project_id FROM threads t JOIN tasks k ON k.id = t.task_id
              WHERE t.id = ?1 AND t.kind = 'task' AND k.state = 'done'",
        [thread_id],
        settled_task,
    )?;
    Ok(match task {
        Some(task) if current_run(connection, &task.id)?.is_none() => Some(task),
        _ => None,
    })
}

/// Whether a thread's step waits on something outside.
pub fn waits_outside(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let waits = first(
        connection,
        "SELECT a.id FROM threads t JOIN runs r ON r.task_id = t.task_id AND r.state = 'running'
            JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
            JOIN node_attempts a ON a.node_id = n.id AND a.state = 'held' AND a.hold_reason = 'external'
            WHERE t.id = ?1 LIMIT 1",
        [thread_id],
        |_| Ok(()),
    )?;
    Ok(waits.is_some())
}

/// Whether a turn worked toward its thread's goal.
pub fn was_for_a_goal(connection: &Connection, turn_id: &str) -> Result<bool, ReadError> {
    let goal = "SELECT goal_revision IS NOT NULL FROM turn_deliveries WHERE id = ?1";
    Ok(first(connection, goal, [turn_id], |row| row.get(0))?.unwrap_or(false))
}

/// The session a turn ran in, and the model of the turn.
#[derive(Clone, Debug)]
pub struct RanIn {
    pub session_id: String,
    pub agent_id: String,
    pub account_id: Option<String>,
    /// The model the turn itself was on, where it said.
    pub turn_model: Option<String>,
    pub session_model: Option<String>,
}

pub fn ran_in(connection: &Connection, turn_id: &str) -> Result<Option<RanIn>, ReadError> {
    first(
        connection,
        "SELECT s.id, s.agent_id, s.account_id, t.model, s.model FROM turn_deliveries t
            JOIN provider_sessions s ON s.id = t.provider_session_id WHERE t.id = ?1",
        [turn_id],
        |row| {
            Ok(RanIn {
                session_id: row.get(0)?,
                agent_id: row.get(1)?,
                account_id: row.get(2)?,
                turn_model: row.get(3)?,
                session_model: row.get(4)?,
            })
        },
    )
}

/// The session last on a thread.
pub fn latest_session(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<String>, ReadError> {
    let latest = "SELECT id FROM provider_sessions WHERE thread_id = ?1 ORDER BY started_at DESC, rowid DESC LIMIT 1";
    first(connection, latest, [thread_id], |row| row.get(0))
}

fn latest_turn(connection: &Connection, thread_id: &str) -> Result<Option<String>, ReadError> {
    let latest = "SELECT id FROM turn_deliveries WHERE thread_id = ?1 ORDER BY requested_at DESC, rowid DESC LIMIT 1";
    first(connection, latest, [thread_id], |row| row.get(0))
}

/// Whether something said to a thread waits for its next turn.
pub fn is_queued(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let queued = "SELECT 1 FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' LIMIT 1";
    Ok(first(connection, queued, [thread_id], |_| Ok(()))?.is_some())
}

/// Whether another turn of the thread's comes: more input waits, or a helper of its lead's is at work, whose result starts one
/// (ADR-087).
pub fn another_comes(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let helped = "SELECT 1 FROM helpers h JOIN threads t ON t.task_id = h.task_id AND t.id = ?1 AND t.kind = 'task'
            WHERE h.state = 'working' LIMIT 1";
    Ok(is_queued(connection, thread_id)?
        || first(connection, helped, [thread_id], |_| Ok(()))?.is_some())
}

/// Whether a turn is its thread's latest still, with nothing said to it since.
pub fn is_last_word(
    connection: &Connection,
    thread_id: &str,
    turn_id: &str,
) -> Result<bool, ReadError> {
    let latest = latest_turn(connection, thread_id)?;
    Ok(latest.as_deref() == Some(turn_id) && !is_queued(connection, thread_id)?)
}

/// Whether a step's attempt, as its agent's turn ended, is past what that turn's end decides (`pastTurn`): it reported
/// meanwhile, or ended otherwise, or the thread has had a turn since, which may yet report and whose own end decides. Read
/// again where it decides, as the git a round's end reads can take a while.
pub fn past_turn(
    connection: &Connection,
    (thread_id, turn_id): (&str, &str),
    attempt_id: &str,
) -> Result<bool, ReadError> {
    let state: Option<String> = first(
        connection,
        "SELECT state FROM node_attempts WHERE id = ?1",
        [attempt_id],
        |row| row.get(0),
    )?;
    let open = matches!(
        state.as_deref(),
        Some("admitted" | "running" | "waiting_attention")
    );
    let latest = latest_turn(connection, thread_id)?;
    Ok(!open || latest.is_some_and(|latest| latest != turn_id))
}

/// How many of the thread's latest turns, up to this one, ended having done nothing at all, in a row (`blanks`): each completed
/// having used no tokens, as its agent said, and said or did nothing. None where it isn't its latest, or didn't end so.
pub fn blanks(connection: &Connection, thread_id: &str, turn_id: &str) -> Result<usize, ReadError> {
    let turns: Vec<(String, bool)> = rows(
        connection,
        &format!(
            "SELECT d.id, coalesce(d.state = 'completed' AND d.error_class IS NULL AND json_extract(d.usage, '$.totalTokens') = 0
              AND NOT EXISTS (SELECT 1 FROM thread_items i WHERE i.delivery_id = d.id AND i.kind <> 'user_message'), 0) AS blank
            FROM turn_deliveries d WHERE d.thread_id = ?1 ORDER BY d.requested_at DESC, d.rowid DESC LIMIT {}",
            BLANKS + 1
        ),
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if turns.first().is_none_or(|(latest, _)| latest != turn_id) {
        return Ok(0);
    }
    Ok(turns.iter().take_while(|(_, blank)| *blank).count())
}

/// Whether an agent on the thread asked the person a question they haven't answered, or whose answer waits for a place to be
/// told; or, on a task's thread, its lead waits on them.
pub fn asking(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let asks = first(
        connection,
        "SELECT 1 FROM attention_requests
            WHERE ((kind = 'question' AND thread_id = ?1
                AND (state = 'open' OR (state = 'answered' AND json_extract(payload, '$.waitsForPlace') IS NOT NULL)))
              OR (kind = 'stuck' AND state = 'open' AND task_id = (SELECT task_id FROM threads WHERE id = ?1 AND kind = 'task')
                AND json_extract(payload, '$.why') = 'waiting_on_person')) LIMIT 1",
        [thread_id],
        |_| Ok(()),
    )?;
    Ok(asks.is_some())
}
