//! A goal's own turns: started, ended, reported on by the lead in one, and stopped.

use althar_kit::js::{length, trim};
use althar_record::json::Json;
use althar_record::ledger::Statement;
use althar_record::rusqlite::{Connection, Params};
use althar_record::{Writing, sql};
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::ThreadGoal;

use super::{GOAL_LENGTH, GoalSetter, runnable_goal};

/// Changes a thread's goal where it stands as `statement` says, and its task's card with it: whether it did.
fn changed(
    writing: &Writing<'_>,
    thread_id: &str,
    statement: Statement,
    params: impl Params,
) -> Result<bool, ActError> {
    if writing.run(statement, params)? == 0 {
        return Ok(false);
    }
    let task_id: Option<Option<String>> = writing.read(|connection| {
        let task = "SELECT task_id FROM threads WHERE id = ?1";
        first(connection, task, [thread_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    if let Some(task_id) = task_id.flatten() {
        touch_task(writing, &task_id)?;
    }
    Ok(true)
}

/// Pauses a goal under way, `detail` saying why: a stop invalidates both work waiting to go out and the running turn's
/// permission to report a result.
pub fn pause_goal(
    writing: &Writing<'_>,
    thread_id: &str,
    detail: Option<&str>,
) -> Result<(), ActError> {
    let statement = sql!(
        "UPDATE thread_goals SET status = 'paused', generation = generation + 1, detail = ?1
        WHERE thread_id = ?2 AND status = 'active'"
    );
    changed(writing, thread_id, statement, (detail, thread_id)).map(drop)
}

/// As [`pause_goal`], of a task's own thread.
pub fn pause_task_goal(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    let thread: Option<String> = writing.read(|connection| {
        let own = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
        first(connection, own, [task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    match thread {
        Some(thread_id) => pause_goal(writing, &thread_id, None),
        None => Ok(()),
    }
}

/// The goal's own turn under way on a thread.
pub fn goal_round_in_progress(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT id FROM turn_deliveries WHERE thread_id = ?1 AND goal_round = 1 AND state IN ('pending', 'delivered')",
        [thread_id],
        |row| row.get(0),
    )
}

/// Whether a turn for the goal as it was may go out, counting it where it is Althar's own (`automatic`): not once the goal
/// changed, waits or is out of turns.
pub fn start_goal_round(
    writing: &Writing<'_>,
    thread_id: &str,
    goal: &ThreadGoal,
    automatic: bool,
) -> Result<bool, ActError> {
    let now =
        writing.read(|connection| runnable_goal(connection, thread_id).map_err(ActError::from))?;
    if now.map(|now| now.revision) != Some(goal.revision) {
        return Ok(false);
    }
    if !automatic {
        return Ok(true);
    }
    let statement = sql!(
        "UPDATE thread_goals SET rounds = rounds + 1
        WHERE thread_id = ?1 AND generation = ?2 AND status = 'active' AND rounds < round_limit"
    );
    let of = (thread_id, goal.revision);
    changed(writing, thread_id, statement, of)
}

/// Ends a goal's turn: one that failed blocks the goal, saying so, and its last leaves it out of turns.
pub fn end_goal_round(
    writing: &Writing<'_>,
    thread_id: &str,
    revision: i64,
    failure: Option<&str>,
) -> Result<(), ActError> {
    let statement = sql!(
        "UPDATE thread_goals SET status = CASE WHEN ?1 IS NULL THEN 'limited' ELSE 'blocked' END, detail = ?1
        WHERE thread_id = ?2 AND generation = ?3 AND status = 'active' AND (?1 IS NOT NULL OR rounds >= round_limit)"
    );
    let of = (failure, thread_id, revision);
    changed(writing, thread_id, statement, of).map(drop)
}

/// Blocks a goal whose lead's session went by itself, unless a run goes on: a workflow's steps have their own recovery, and
/// a goal that stands alone needs a way to start its lead again that shows.
pub fn block_goal_after_disconnect(
    writing: &Writing<'_>,
    thread_id: &str,
    session_id: &str,
) -> Result<(), ActError> {
    let goal =
        writing.read(|connection| runnable_goal(connection, thread_id).map_err(ActError::from))?;
    let Some(goal) = goal else {
        return Ok(());
    };
    let last: Option<String> = writing.read(|connection| {
        first(
            connection,
            "SELECT s.id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
            WHERE t.id = ?1
              AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state = 'running')
            ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1",
            [thread_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    if last.as_deref() != Some(session_id) {
        return Ok(());
    }
    let why = "The lead disconnected. Resume the goal to try again.";
    end_goal_round(writing, thread_id, goal.revision, Some(why))
}

/// How a goal stands, as its lead reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reported {
    Progress,
    Complete,
    Blocked,
}

/// A goal's report as a lead gives it: how it stands, in its words, and the turn it says it is in, where it says one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalReport {
    pub status: Reported,
    pub detail: String,
    pub turn: Option<String>,
}

/// A tool's refusal, in the words the agent reads.
fn tool_refused(words: &str) -> ReadError {
    ReadError::Refused {
        by: "ToolRefused",
        words: words.to_owned(),
    }
}

/// report_goal's input, read: a status and a short report, or why it is none.
pub fn goal_report_of(input: &Json) -> Result<GoalReport, ReadError> {
    let refused = || {
        tool_refused("Give a progress update, completion evidence, or a blocker in a short report.")
    };
    let turn = input.get("turn").ok_or_else(refused)?;
    let status = match input.text_of("status") {
        Some("progress") => Reported::Progress,
        Some("complete") => Reported::Complete,
        Some("blocked") => Reported::Blocked,
        _ => return Err(refused()),
    };
    let detail = trim(input.text_of("detail").unwrap_or_default());
    if !(1..=GOAL_LENGTH).contains(&length(detail)) {
        return Err(refused());
    }
    let turn = match turn {
        Json::Text(turn) => Some(turn.clone()),
        _ => None,
    };
    Ok(GoalReport {
        status,
        detail: detail.to_owned(),
        turn,
    })
}

/// Who reports: the lead's thread and session, and the turn it is in, as the tool server has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reporter {
    pub thread_id: String,
    pub session_id: String,
    pub turn_id: Option<String>,
}

/// Keeps a report, and says so to the lead. Only the live turn that was given the goal as it stands may report on it.
pub fn report_goal(
    writing: &Writing<'_>,
    by: &Reporter,
    report: &GoalReport,
) -> Result<&'static str, ActError> {
    let no_longer = || tool_refused("This turn no longer holds the active goal.").into();
    let Some(turn_id) = by.turn_id.as_ref().filter(|_| by.turn_id == report.turn) else {
        return Err(no_longer());
    };
    // Written out for each: progress leaves the goal under way, the others end it.
    let of = (&report.detail, &by.thread_id, turn_id, &by.session_id);
    let statement = match report.status {
        Reported::Progress => sql!(
            "UPDATE thread_goals SET progress = ?1
            WHERE thread_id = ?2 AND status = 'active'
              AND EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.id = ?3
                AND d.thread_id = thread_goals.thread_id AND d.provider_session_id = ?4
                AND d.state = 'delivered' AND d.goal_revision = thread_goals.generation)"
        ),
        Reported::Complete => sql!(
            "UPDATE thread_goals SET status = 'complete', detail = ?1
            WHERE thread_id = ?2 AND status = 'active'
              AND EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.id = ?3
                AND d.thread_id = thread_goals.thread_id AND d.provider_session_id = ?4
                AND d.state = 'delivered' AND d.goal_revision = thread_goals.generation)"
        ),
        Reported::Blocked => sql!(
            "UPDATE thread_goals SET status = 'blocked', detail = ?1
            WHERE thread_id = ?2 AND status = 'active'
              AND EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.id = ?3
                AND d.thread_id = thread_goals.thread_id AND d.provider_session_id = ?4
                AND d.state = 'delivered' AND d.goal_revision = thread_goals.generation)"
        ),
    };
    if !changed(writing, &by.thread_id, statement, of)? {
        return Err(no_longer());
    }
    Ok(match report.status {
        Reported::Progress => "Goal progress recorded.",
        Reported::Complete => "Goal completion and evidence recorded.",
        Reported::Blocked => "Goal blocker recorded. Further goal turns are on hold.",
    })
}

/// The live turn a goal is asked for in, as the tool server read it (`Errands.turn`).
#[derive(Clone, Debug, Default)]
pub struct AskingTurn {
    /// A reviewer's, which sets no goal.
    pub reviewer: bool,
    pub turn_id: Option<String>,
    pub by_person: bool,
    /// The person's messages in it.
    pub messages: Vec<String>,
    /// Those a client on the socket sent.
    pub socket_messages: Vec<String>,
}

/// Who sent the message a goal is asked for by, as `set_goal` names it: one of the live turn's, the person's from their
/// window or a paired device, or a socket's, which gives none of their word; none for any other, as one not in the turn, or
/// news, a lead's or Althar's. No agent sets a goal on its own.
pub fn goal_asked_in(
    connection: &Connection,
    turn: &AskingTurn,
    message: &str,
) -> Result<Option<GoalSetter>, ReadError> {
    let names = |messages: &[String]| messages.iter().any(|one| one == message);
    if turn.reviewer || turn.turn_id.is_none() {
        return Ok(None);
    }
    if names(&turn.socket_messages) {
        return Ok(Some(GoalSetter::Socket));
    }
    if !turn.by_person || !names(&turn.messages) {
        return Ok(None);
    }
    let said: Option<Option<String>> = first(
        connection,
        "SELECT sender_kind FROM user_inputs WHERE id = ?1",
        [message],
        |row| row.get(0),
    )?;
    let setter = said.flatten().and_then(|kind| GoalSetter::named(&kind));
    Ok(setter.filter(|setter| *setter != GoalSetter::Socket))
}
