//! What an errand says and what is read of it (packages/runtime/src/connections/errands): its steps in words, the notes it
//! leaves in its thread, its open steps as a brief says them, and how a step's own action stands. What a card says of one
//! is `althar-rt-read`'s.

pub mod labels;
pub mod notes;
pub mod step_notes;
pub mod step_words;

use althar_record::json::Json;
use althar_record::rusqlite::{Connection, params};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use serde::Deserialize;

/// Whose open errands' lines are read.
#[derive(Clone, Copy, Debug)]
pub enum LinesOf<'a> {
    /// A project's, each with the person's words and its id, as the coordinator reads them.
    Project(&'a str),
    /// The steps that name one task of it.
    Task { project: &'a str, task: &'a str },
}

/// What a waiting step waits for, in a few words of its record's.
fn waits_line(waits: &str) -> Result<String, ReadError> {
    #[derive(Deserialize)]
    struct Kept {
        kind: String,
        target: String,
    }
    let waits: Vec<Kept> = serde_json::from_str(waits)
        .map_err(|error| ReadError::unreadable("an errand's waits", error))?;
    let said: Vec<String> = (waits.iter())
        .map(|wait| format!("{} {}", wait.kind.replace('_', " "), wait.target))
        .collect();
    let line = said.join(", ");
    Ok(if line.is_empty() {
        "the next step".to_owned()
    } else {
        line
    })
}

/// Open errands' waiting steps, a line each: told on first start, recovery and after compaction, independent of any
/// session.
pub fn lines(connection: &Connection, of: LinesOf<'_>) -> Result<Vec<String>, ReadError> {
    let (project, task) = match of {
        LinesOf::Project(project) => (project, None),
        LinesOf::Task { project, task } => (project, Some(task)),
    };
    let steps = rows(
        connection,
        "SELECT e.id, e.words, e.state, e.reason, s.tool, s.target, s.head, s.waits FROM errands e
    JOIN errand_steps s ON s.errand_id = e.id WHERE e.project_id = ?1 AND e.state IN ('open', 'paused')
      AND s.state = 'waiting' AND (?2 IS NULL OR s.task_id = ?2)
    ORDER BY e.created_at, e.rowid, s.position",
        params![project, task],
        |row| {
            Ok(Step {
                id: row.get(0)?,
                words: row.get(1)?,
                paused: row.get::<_, String>(2)? == "paused",
                reason: row.get(3)?,
                tool: row.get(4)?,
                target: row.get(5)?,
                head: row.get(6)?,
                waits: row.get(7)?,
            })
        },
    )?;
    (steps.into_iter())
        .map(|step| step.line(task.is_some()))
        .collect()
}

struct Step {
    id: String,
    words: String,
    paused: bool,
    reason: Option<String>,
    tool: String,
    target: String,
    head: Option<String>,
    waits: String,
}

impl Step {
    fn line(self, of_task: bool) -> Result<String, ReadError> {
        let stands = if self.paused { "Paused" } else { "Waiting" };
        let target = &self.target;
        let why = match self.reason {
            Some(reason) => reason,
            None => waits_line(&self.waits)?,
        };
        if of_task {
            return Ok(format!("{stands} for {target}: {why}."));
        }
        let tool = self.tool.replace('_', " ");
        let head = self
            .head
            .map_or_else(String::new, |head| format!(" at {head}"));
        let words = Json::Text(self.words).text();
        let id = &self.id;
        Ok(format!(
            "{stands}: {tool} {target}{head} — {why}. Asked: {words} (errand {id})."
        ))
    }
}

/// How a step's own action stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptState {
    /// Under way.
    Intended,
    /// Asked for, with its answer lost.
    Uncertain,
    /// Confirmed and its line not said yet, as when Althar stopped between the host's answer and the step's close.
    Unsaid,
}

/// A step's own action as its receipts have it (errandReceipts.ts). Only the step's own call settles it: it reads the host
/// back and finishes the step, with its line, doing nothing twice. None where nothing of it is open. The sweeps never close
/// such a step themselves.
pub fn step_receipt(
    connection: &Connection,
    project_id: &str,
    tool: &str,
    target: &str,
) -> Result<Option<(String, ReceiptState)>, ReadError> {
    let open = first(
        connection,
        "SELECT id, state FROM mutation_receipts WHERE project_id = ?1 AND operation = ?2
        AND target = ?3 AND (state NOT IN ('confirmed', 'failed') OR (state = 'confirmed' AND said_at IS NULL))
      ORDER BY created_at DESC, rowid DESC LIMIT 1",
        params![project_id, tool, target],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    Ok(open.map(|(id, state)| {
        let state = match state.as_str() {
            "confirmed" => ReceiptState::Unsaid,
            "intended" => ReceiptState::Intended,
            _ => ReceiptState::Uncertain,
        };
        (id, state)
    }))
}
