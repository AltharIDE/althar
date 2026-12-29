//! What a task's or a pull request's errands still have to do, as records its card says in its own words (`keptSteps`,
//! packages/runtime/src/connections/errands/errands.ts), and whether what a step waits for of a task has come
//! (`taskWaitStatus`, errandTaskWaits.ts there).

use std::collections::HashSet;

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::Value;

use super::errand_words::{Errand, merge_goes};
use crate::json::{parse, text, text_or_none};

/// What a step can wait for of a task, told from what the record has of it.
const OF_A_TASK: [&str; 3] = ["review_settled", "checks_passed", "lead_done"];

/// Of a task, or the merges of one pull request: by its address, or its task's while the step names only the task.
#[derive(Clone, Copy)]
pub enum Of<'a> {
    Task(&'a str),
    PullRequest { url: &'a str, task_id: &'a str },
}

/// Open and paused errands' waiting steps, oldest first, with why one is paused, whether its task's results have come, and
/// where a merge stands as the merge line last noted it, with why where it can't go on.
pub fn kept_steps(connection: &Connection, of: Of<'_>) -> Result<Vec<Errand>, ReadError> {
    let (asked, task_id, url) = match of {
        Of::Task(task_id) => ("STEP.task_id = ?1 AND ?2 = ''", task_id, String::new()),
        Of::PullRequest { url, task_id } => (
            "STEP.tool = 'merge_pull_request' AND (lower(STEP.target) = ?2 OR (STEP.task_id = ?1 AND STEP.target LIKE 'task:%'))",
            task_id,
            url.to_lowercase(),
        ),
    };
    // Each errand with a step asked for, all it still has to do: what comes before a merge decides whether the merge is on
    // its way.
    let found = rows(
        connection,
        &format!(
            "SELECT e.id, e.project_id, e.message_id, e.state, e.reason, s.tool, s.target, s.head, s.says, s.request, s.waits,
      (SELECT o.payload FROM observations o WHERE o.subject_type = 'merge_line'
        AND o.subject_id = e.id || '/' || s.step_key AND o.kind = 'stands' ORDER BY o.rowid DESC LIMIT 1) AS stands,
      ({}) AS asked
    FROM errands e JOIN errand_steps s ON s.errand_id = e.id
    WHERE e.state IN ('open', 'paused') AND s.state = 'waiting'
      AND e.id IN (SELECT a.errand_id FROM errand_steps a WHERE a.state = 'waiting' AND {})
    ORDER BY e.created_at, e.rowid, s.position",
            asked.replace("STEP", "s"),
            asked.replace("STEP", "a"),
        ),
        (task_id, &url),
        |row| {
            let request: String = row.get(9)?;
            let waits: String = row.get(10)?;
            let errand = Errand {
                id: row.get(0)?,
                message_id: row.get(2)?,
                paused: row.get::<_, String>(3)? == "paused",
                reason: row.get(4)?,
                tool: row.get(5)?,
                target: row.get(6)?,
                head: row.get(7)?,
                says: row.get(8)?,
                request: parse(&request),
                waits: parse(&waits).as_array().cloned().unwrap_or_default(),
                ..Errand::default()
            };
            let stands: Option<String> = row.get(11)?;
            Ok((errand, row.get::<_, String>(1)?, stands, row.get::<_, bool>(12)?))
        },
    )?;
    // The errands whose next steps so far don't all go on by themselves as merges: what comes after in them waits for that.
    let mut held: HashSet<String> = HashSet::new();
    let mut kept = Vec::new();
    for (mut errand, project_id, stands, asked) in found {
        let stands = stands.map_or(Value::Null, |payload| parse(&payload));
        // What the line noted is about one of its task's pull requests, where it names one: not said of the others.
        let about = match of {
            Of::Task(_) => true,
            Of::PullRequest { .. } => {
                text_or_none(&stands, "url").is_none_or(|about| about.to_lowercase() == url)
            }
        };
        errand.stands = text_or_none(&stands, "state").map(str::to_owned);
        errand.why = (text_or_none(&stands, "why").filter(|_| about)).map(str::to_owned);
        if awaits_a_task(&errand.waits) {
            let waits = task_waits(connection, &project_id, &errand.waits)?;
            errand.due = Some(waits == TaskWaits::Ready);
        }
        // After a step that isn't a merge on its way (a tag, an approval, a merge held or stuck), it isn't on its way either:
        // what holds its errand is said of that step, never as this one's. Nor is one held for another of its task's pull
        // requests.
        errand.blocked = held.contains(&errand.id) || (!about && errand.paused);
        if !merge_goes(&errand) {
            held.insert(errand.id.clone());
        }
        if asked {
            kept.push(errand);
        }
    }
    Ok(kept)
}

/// How the results of a task's that a step waits for stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskWaits {
    /// Each is on record.
    Ready,
    Waiting,
    /// One can't come any more, and why.
    Unreachable(String),
}

/// Whether any of these waits is for a task's results.
pub fn awaits_a_task(waits: &[Value]) -> bool {
    waits
        .iter()
        .any(|wait| OF_A_TASK.contains(&text(wait, "kind")))
}

/// How the task's results these wait for stand, those recorded before the errand was kept included; a wait of any other kind
/// isn't asked.
pub fn task_waits(
    connection: &Connection,
    project_id: &str,
    waits: &[Value],
) -> Result<TaskWaits, ReadError> {
    let mut waiting = false;
    for wait in waits {
        let (kind, target) = (text(wait, "kind"), text(wait, "target"));
        if !OF_A_TASK.contains(&kind) {
            continue;
        }
        let task: Option<(String, String, String)> = first(
            connection,
            "SELECT id, slug, state FROM tasks WHERE project_id = ?1 AND (id = ?2 OR slug = ?2)",
            (project_id, target),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let Some((task, slug, state)) = task else {
            let why = format!("There is no task “{target}” in this project.");
            return Ok(TaskWaits::Unreachable(why));
        };
        let pulls = pulls_of(connection, &task)?;
        let met = match kind {
            "checks_passed" => {
                let passed = |(_, state, passed): &Pull| state != "closed" && *passed;
                !pulls.is_empty() && pulls.iter().all(passed)
            }
            "lead_done" => {
                is_there(connection, &format!("{REPORTED} AND i.step IN ('implement', 'settle') LIMIT 1"), &task)?
                    || is_there(connection, &format!("{FINISHED} AND n.node_key IN ('implement', 'settle') LIMIT 1"), &task)?
            }
            _ => {
                is_there(connection, &format!("{REPORTED} AND i.step = 'review'
              AND (json_extract(i.content, '$.verdict') = 'pass' OR json_array_length(i.content, '$.findings') = 0) LIMIT 1"), &task)?
                    || is_there(connection, &format!("{FINISHED} AND (
          (n.node_key = 'review' AND (json_extract(a.output, '$.verdict') = 'pass' OR json_extract(a.output, '$.findings') = 0))
          OR (n.node_key = 'settle' AND (json_extract(a.output, '$.tiny') IS NOT NULL OR json_extract(a.output, '$.unreviewed') = 1)))
        UNION ALL SELECT 1 FROM merge_reviews WHERE task_id = ?1 AND state = 'clear' LIMIT 1"), &task)?
            }
        };
        if met {
            continue;
        }
        let merged = !pulls.is_empty() && pulls.iter().all(|(_, state, _)| state == "merged");
        let ended = match state.as_str() {
            "abandoned" => "was discarded",
            _ if merged => "merged",
            "done" => "was settled",
            _ => {
                waiting = true;
                continue;
            }
        };
        let result = match kind {
            "lead_done" => "a finished lead step",
            "review_settled" => "a settled review",
            _ => "passing checks",
        };
        let why = format!("Task “{slug}” {ended} without a record of {result}.");
        return Ok(TaskWaits::Unreachable(why));
    }
    Ok(match waiting {
        true => TaskWaits::Waiting,
        false => TaskWaits::Ready,
    })
}

const REPORTED: &str = "SELECT 1 FROM threads t JOIN thread_items i ON i.thread_id = t.id
      WHERE t.task_id = ?1 AND t.kind = 'task' AND i.kind = 'step_result' AND i.undone_at IS NULL";
const FINISHED: &str = "SELECT 1 FROM runs r JOIN workflow_executions e ON e.run_id = r.id
      JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
      WHERE r.task_id = ?1 AND a.state = 'succeeded'";

fn is_there(connection: &Connection, sql: &str, task_id: &str) -> Result<bool, ReadError> {
    Ok(first(connection, sql, [task_id], |_| Ok(()))?.is_some())
}

/// A repository's pull request of a task's: which, its state, and whether its checks passed.
type Pull = (String, String, bool);

/// A task's pull requests, one a repository: the open one if there is one, else the newest (ADR-034).
fn pulls_of(connection: &Connection, task_id: &str) -> Result<Vec<Pull>, ReadError> {
    let found: Vec<(String, Option<bool>)> = rows(
        connection,
        "SELECT l.snapshot,
        CASE
          WHEN json_extract(l.snapshot, '$.checks.sha') = json_extract(l.snapshot, '$.headSha')
            THEN json_extract(l.snapshot, '$.checks.outcome') = 'passed'
          WHEN l.state = 'merged' THEN (
            SELECT json_extract(o.payload, '$.outcome') = 'passed' FROM observations o
            WHERE o.subject_type = 'external_link' AND o.subject_id = l.id AND o.kind = 'checks'
              AND json_extract(o.payload, '$.sha') = json_extract(l.snapshot, '$.headSha')
            ORDER BY o.rowid DESC LIMIT 1
          )
          ELSE 0
        END AS checks_passed
      FROM external_links l WHERE l.task_id = ?1 AND l.kind = 'change'
      ORDER BY l.created_at, l.rowid",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut latest: Vec<Pull> = Vec::new();
    for (snapshot, passed) in found {
        let pull = parse(&snapshot);
        let Some(state) = text_or_none(&pull, "state") else {
            continue;
        };
        let Some(repository) = repository_of(&pull) else {
            continue;
        };
        let one = (repository, state.to_owned(), passed == Some(true));
        match latest.iter_mut().find(|(at, _, _)| *at == one.0) {
            None => latest.push(one),
            Some(before) if before.1 != "open" => *before = one,
            Some(_) => {}
        }
    }
    Ok(latest)
}

/// The repository a pull request is in, as it is told from another; none where its snapshot doesn't say.
pub fn repository_of(pull: &Value) -> Option<String> {
    let parts = pull.get("repository")?.as_array()?;
    let parts: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
    Some(parts.join("/").to_lowercase())
}
