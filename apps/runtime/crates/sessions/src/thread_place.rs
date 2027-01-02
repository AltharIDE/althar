//! Where a thread's session starts (packages/runtime/src/sessions/threadPlace.ts): its project, the lead a review on it
//! reviews, and the worker its task runs on.

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use crate::lead_choice::LeadChoice;

/// The step a review after a merge is, on a thread of its own.
const MERGE_REVIEW: &str = "merge_review";

/// Where a thread's session starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadPlace {
    pub project_id: String,
    /// On a review's thread, the lead it reviews, as it leads now on the task's thread.
    pub lead: Option<LeadChoice>,
}

/// The task's lead as it leads now: its live session; else the last that took the thread over, not a start or a switch
/// that failed or is still under way, which left the lead before it where it was.
fn lead_of(
    connection: &Connection,
    task_id: &str,
    live: impl FnOnce(&str) -> Option<String>,
) -> Result<Option<LeadChoice>, ReadError> {
    let thread: Option<String> = first(
        connection,
        "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(thread) = thread else {
        return Ok(None);
    };
    let (sql, id) = match live(&thread) {
        Some(session) => (
            "SELECT agent_id, model FROM provider_sessions WHERE id = ?1",
            session,
        ),
        None => (
            "SELECT agent_id, model FROM provider_sessions WHERE thread_id = ?1 AND state NOT IN ('failed', 'starting')
              ORDER BY started_at DESC, rowid DESC LIMIT 1",
            thread,
        ),
    };
    first(connection, sql, [id], |row| {
        Ok(LeadChoice {
            agent_id: row.get(0)?,
            model: row.get(1)?,
            effort: None,
        })
    })
}

/// A thread's project, and on a review's thread the lead it reviews; none for a thread that isn't there. `live` says the
/// session this runtime has on a thread.
pub fn place_of(
    connection: &Connection,
    thread_id: &str,
    live: impl FnOnce(&str) -> Option<String>,
) -> Result<Option<ThreadPlace>, ReadError> {
    let thread = first(
        connection,
        "SELECT project_id, kind, node_key, task_id FROM threads WHERE id = ?1",
        [thread_id],
        |row| {
            let kind: String = row.get(1)?;
            let step: Option<String> = row.get(2)?;
            // A review after merge too, on a thread of its own: never on the lead's agent and model either.
            let review = kind == "step" && matches!(step.as_deref(), Some("review" | MERGE_REVIEW));
            let task: Option<String> = row.get(3)?;
            Ok((row.get(0)?, task.filter(|_| review)))
        },
    )?;
    let Some((project_id, reviewed)) = thread else {
        return Ok(None);
    };
    let lead = match reviewed {
        None => None,
        Some(task_id) => lead_of(connection, &task_id, live)?,
    };
    Ok(Some(ThreadPlace { project_id, lead }))
}

/// The worker a task's lead runs on, by its project's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadWorker {
    pub project_id: String,
    pub worker_id: String,
}

/// The worker a thread's lead starts on, whose word it is what it can start there; none where it runs on this computer.
pub fn lead_worker_of(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<LeadWorker>, ReadError> {
    let found: Option<(String, Option<String>)> = first(
        connection,
        "SELECT t.project_id, (SELECT json_extract(p.parameters, '$.workerId') FROM task_plans p
          WHERE p.state = 'accepted' AND p.task_id = t.task_id ORDER BY p.decided_at DESC, p.rowid DESC LIMIT 1) AS worker_id
      FROM threads t WHERE t.id = ?1 AND t.kind = 'task'",
        [thread_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(found.and_then(|(project_id, worker_id)| {
        Some(LeadWorker {
            project_id,
            worker_id: worker_id?,
        })
    }))
}

/// The worker the task a thread belongs to runs on, whichever of its agents the thread is: a reviewer reads the folders its
/// lead works in, which are there.
pub fn worker_of(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<LeadWorker>, ReadError> {
    let lead: Option<String> = first(
        connection,
        "SELECT lead.id FROM threads t JOIN threads lead ON lead.task_id = t.task_id AND lead.kind = 'task'
        WHERE t.id = ?1 ORDER BY lead.created_at, lead.rowid LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    match lead {
        Some(lead) => lead_worker_of(connection, &lead),
        None => Ok(None),
    }
}
