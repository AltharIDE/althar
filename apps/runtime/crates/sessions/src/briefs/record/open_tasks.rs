//! Every open task, newest first, as a brief describes it: where it stands, who does it, and what waits on the person, none
//! left out. Asides, chats on Scratch, stay out of it. Past the newest [`TASKS_IN_FULL`], each is shorter, without its
//! plan or its lead's last report, which read_task gives. Read from the records and the task's worktree.

use std::path::Path;

use althar_git::Git;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, params};
use althar_rt_place::task_kinds::aside_in;
use althar_rt_store::plan_parameters::{PlanParameters, PlanStep, StepKey};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, ReadError};
use althar_rules::tools::plain_title;
use futures_util::future::BoxFuture;
use futures_util::{FutureExt, StreamExt, stream};
use serde_json::Value;

use super::cut;
use crate::briefs::news::{ModelNames, end_words, team_of};

/// How many open tasks, newest first, a brief describes in full; each past them is a line: where it stands, who leads it,
/// and what waits on the person.
const TASKS_IN_FULL: usize = 25;

/// How much of a lead's last report, or of what a stuck step says, a brief carries.
const REPORT_LENGTH: usize = 600;
const DETAIL_LENGTH: usize = 200;

/// How many tasks' branches git is asked about at once: the brief is in the way of the person's words.
const AT_ONCE: usize = 4;

/// A task's pull request that is open, and the worktree its branch is in.
struct Pull {
    url: String,
    draft: bool,
    pushed: Option<String>,
    worktree: Option<String>,
}

/// An open task, as the record has it.
struct Task {
    id: String,
    slug: String,
    title: String,
    state: String,
    thread_id: String,
    plan_state: Option<String>,
    parameters: Option<String>,
    starts_at: Option<String>,
    run_state: Option<String>,
    step: Option<String>,
    lead: Option<String>,
    lead_model: Option<String>,
}

/// An open task with what is read of it besides: what of it waits on the person, its pull requests, and what its lead last
/// reported.
struct Read {
    task: Task,
    full: bool,
    calls: Vec<String>,
    /// It has a pull request, open or not.
    changed: bool,
    pulls: Vec<Pull>,
    report: String,
}

/// The project's open tasks as the record has them.
pub struct OpenTasks(Vec<Read>);

/// A call waiting on the person, in words.
fn call_words(kind: &str, payload: &str, title: Option<&str>) -> Result<String, ReadError> {
    let payload: Value = serde_json::from_str(payload)
        .map_err(|error| ReadError::unreadable("a call waiting on the person", error))?;
    let words = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or_default();
    Ok(match kind {
        "permission" => {
            let title = title.map_or_else(String::new, |title| format!(": {}", plain_title(title)));
            format!("a permission request{title}")
        }
        "question" => {
            let fields = payload.get("fields").and_then(Value::as_array);
            let asked: Vec<&str> = (fields.into_iter().flatten())
                .filter_map(|field| field.get("question").and_then(Value::as_str))
                .filter(|question| !question.is_empty())
                .collect();
            let asked = if asked.is_empty() {
                words("message").to_owned()
            } else {
                asked.join(" / ")
            };
            format!("a question from its lead: {}", cut(&asked, DETAIL_LENGTH))
        }
        "stuck" => {
            let step = Some(words("step"))
                .filter(|step| !step.is_empty())
                .unwrap_or("step");
            let detail = match words("detail") {
                "" => String::new(),
                detail => format!(": {}", cut(detail, DETAIL_LENGTH)),
            };
            format!("its {step} step can't go on without them{detail}")
        }
        kind => format!("a call about {}", kind.replace('_', " ")),
    })
}

/// The calls of a task that wait on the person, oldest first.
fn calls_of(connection: &Connection, task_id: &str) -> Result<Vec<String>, ReadError> {
    let calls: Vec<(String, String, Option<String>)> = rows(
        connection,
        "SELECT a.kind, a.payload, p.title FROM attention_requests a LEFT JOIN permission_requests p ON p.id = a.permission_request_id
      WHERE a.task_id = ?1 AND a.state = 'open' ORDER BY a.created_at",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    (calls.iter())
        .map(|(kind, payload, title)| call_words(kind, payload, title.as_deref()))
        .collect()
}

/// What a task's lead said last, finishing its work: nothing where it hasn't yet.
pub(super) fn last_report(connection: &Connection, thread_id: &str) -> Result<String, ReadError> {
    let report: Option<String> = first(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
        AND step IN ('implement', 'settle') ORDER BY sequence DESC LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    let Some(report) = report else {
        return Ok(String::new());
    };
    let report = Json::parse(&report)
        .map_err(|error| ReadError::unreadable("a lead's last report", error))?;
    Ok(js::trim(report.text_of("summary").unwrap_or_default()).to_owned())
}

/// The task's pull requests that are open, and whether it has any at all. Each in its repository's worktree here, as the
/// record of its push says; the task's first, where it doesn't.
fn pulls_of(
    connection: &Connection,
    instance: &Instance,
    task_id: &str,
) -> Result<(bool, Vec<Pull>), ReadError> {
    let changes: Vec<(String, String, Option<String>, Option<String>)> = rows(
        connection,
        "SELECT l.url, l.snapshot,
        (SELECT c.head_commit FROM repository_changes c WHERE c.pull_request_url = l.url ORDER BY c.updated_at DESC LIMIT 1) AS pushed,
        coalesce(
          (SELECT w.path FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            WHERE c.pull_request_url = l.url ORDER BY c.updated_at DESC LIMIT 1),
          (SELECT w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = l.task_id AND w.device_id = ?2 AND w.state = 'ready' ORDER BY b.created_at, b.rowid LIMIT 1)
        ) AS worktree
      FROM external_links l WHERE l.task_id = ?1 AND l.kind = 'change' ORDER BY l.created_at",
        params![task_id, instance.device_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let any = !changes.is_empty();
    let mut pulls = Vec::new();
    for (url, snapshot, pushed, worktree) in changes {
        let snapshot: Value = serde_json::from_str(&snapshot)
            .map_err(|error| ReadError::unreadable("a pull request's snapshot", error))?;
        let text = |key: &str| snapshot.get(key).and_then(Value::as_str);
        if text("state") != Some("open") {
            continue;
        }
        pulls.push(Pull {
            url,
            draft: snapshot.get("draft") == Some(&Value::Bool(true)),
            pushed: text("headSha").map(str::to_owned).or(pushed),
            worktree,
        });
    }
    Ok((any, pulls))
}

/// The project's open tasks, newest first, as the record has them.
pub fn open_tasks(
    connection: &Connection,
    instance: &Instance,
    project_id: &str,
) -> Result<OpenTasks, ReadError> {
    let tasks = rows(
        connection,
        &format!(
            "SELECT k.id, k.slug, k.title, k.state, t.id AS thread_id,
        p.state AS plan_state, p.parameters, p.starts_at, r.state AS run_state,
        (SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          WHERE e.run_id = r.id AND a.state IN ('admitted', 'running', 'held') ORDER BY a.admitted_at DESC LIMIT 1) AS step,
        (SELECT agent_id FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead,
        (SELECT model FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead_model
      FROM tasks k
      JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      LEFT JOIN task_plans p ON p.id = (SELECT id FROM task_plans WHERE task_id = k.id AND state IN ('proposed', 'accepted') ORDER BY proposed_at DESC LIMIT 1)
      LEFT JOIN runs r ON r.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1)
      WHERE k.project_id = ?1 AND k.state IN ('draft', 'open') AND NOT {}
      ORDER BY k.created_at DESC, k.rowid DESC",
            aside_in("k")
        ),
        [project_id],
        |row| {
            Ok(Task {
                id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                state: row.get(3)?,
                thread_id: row.get(4)?,
                plan_state: row.get(5)?,
                parameters: row.get(6)?,
                starts_at: row.get(7)?,
                run_state: row.get(8)?,
                step: row.get(9)?,
                lead: row.get(10)?,
                lead_model: row.get(11)?,
            })
        },
    )?;
    let mut read = Vec::with_capacity(tasks.len());
    for (index, task) in tasks.into_iter().enumerate() {
        let full = index < TASKS_IN_FULL;
        let calls = calls_of(connection, &task.id)?;
        let (changed, pulls) = pulls_of(connection, instance, &task.id)?;
        let report = if full {
            last_report(connection, &task.thread_id)?
        } else {
            String::new()
        };
        read.push(Read {
            task,
            full,
            calls,
            changed,
            pulls,
            report,
        });
    }
    Ok(OpenTasks(read))
}

/// Where a task stands; `working` where an agent is at work on its thread now.
fn stands(task: &Task, working: bool) -> String {
    if task.state == "draft" {
        return match (task.plan_state.as_deref(), &task.starts_at) {
            (Some("proposed"), None) => "Planned, and held by the person: it waits until they start it.",
            (Some("proposed"), Some(_)) => "Planned, and counting down: it starts on its own unless the person holds or changes it.",
            _ => "Drafted, with no plan yet.",
        }
        .to_owned();
    }
    match task.run_state.as_deref() {
        None => "Open, with nothing running.".to_owned(),
        Some("succeeded") if working => "Under way again, after its steps were done.".to_owned(),
        Some("succeeded") => "Ready: its steps are done.".to_owned(),
        Some("failed" | "cancelled") => "Stopped.".to_owned(),
        Some(_) => {
            let step = task.step.as_ref();
            let step = step.map_or_else(String::new, |step| format!(", on its {step} step"));
            format!("Under way{step}.")
        }
    }
}

/// Who does a task: its plan and the lead it has now, or in short, only who leads it.
fn who(read: &Read, models: &ModelNames) -> Vec<String> {
    let task = &read.task;
    let plan: Option<PlanParameters> =
        (task.parameters.as_ref()).and_then(|parameters| serde_json::from_str(parameters).ok());
    let planned: Option<&PlanStep> = (plan.as_ref()).and_then(|plan| {
        plan.steps
            .iter()
            .find(|step| step.key == StepKey::Implement)
    });
    // The lead it has now, where one started and isn't the one its plan named.
    let lead = (task.lead.as_ref())
        .filter(|lead| {
            planned.is_none_or(|planned| {
                planned.agent_id != **lead
                    || task.lead_model.is_some() && planned.model != task.lead_model
            })
        })
        .map(|lead| models.of(lead, task.lead_model.as_deref()));
    if !read.full {
        let name = lead.or_else(|| planned.map(|planned| models.of_step(planned)));
        return name
            .map(|name| format!("Led by {name}."))
            .into_iter()
            .collect();
    }
    let plan = plan.map(|plan| {
        let team = team_of(&plan, |step| models.with_effort(step));
        format!("Plan: {team}; {}.", end_words(plan.end))
    });
    let lead = lead.map(|lead| format!("Its lead now: {lead}."));
    plan.into_iter().chain(lead).collect()
}

/// An open pull request, with how many commits on its branch the person hasn't pushed to it.
async fn pull_words(git: &Git, pull: &Pull) -> String {
    let unpushed = match (&pull.pushed, &pull.worktree) {
        (Some(pushed), Some(worktree)) => {
            let range = format!("{pushed}..HEAD");
            let count = git.git(Path::new(worktree), ["rev-list", "--count", &range]);
            count.await.ok().and_then(|count| count.parse::<u64>().ok())
        }
        _ => None,
    };
    let url = &pull.url;
    let draft = if pull.draft { " (a draft)" } else { "" };
    let unpushed = match unpushed.unwrap_or(0) {
        0 => String::new(),
        unpushed => {
            let commits = if unpushed == 1 { "commit" } else { "commits" };
            format!(", with {unpushed} {commits} on the branch they haven't pushed to it")
        }
    };
    format!("its pull request {url}{draft} is open{unpushed}")
}

/// A task's line, with what waits on the person under it: calls, a pull request with commits they haven't pushed, and a
/// change ready to look over; and what its lead said last, with anything it left open.
async fn described(git: &Git, models: &ModelNames, working: bool, read: &Read) -> String {
    let task = &read.task;
    let mut waits = read.calls.clone();
    for pull in &read.pulls {
        waits.push(pull_words(git, pull).await);
    }
    let done = task.state == "open" && task.run_state.as_deref() == Some("succeeded");
    if done && !working && !read.changed {
        waits.push("the change, to look over and accept".to_owned());
    }
    let mut said = vec![stands(task, working)];
    said.extend(who(read, models));
    let mut line = format!("- {}: {}. {}", task.slug, task.title, said.join(" "));
    if !waits.is_empty() {
        line.push_str(&format!("\n  Waiting on the person: {}.", waits.join("; ")));
    }
    if !read.report.is_empty() {
        let report = cut(&read.report, REPORT_LENGTH).replace('\n', " ");
        line.push_str(&format!("\n  Its lead last reported: {report}"));
    }
    line
}

/// The open tasks in words. `working` says whether an agent is at work on a thread now.
pub async fn open_tasks_words(
    git: &Git,
    models: &ModelNames,
    working: &(dyn Fn(&str) -> bool + Send + Sync),
    OpenTasks(tasks): &OpenTasks,
) -> String {
    if tasks.is_empty() {
        return "The project has no open tasks.".to_owned();
    }
    // Each boxed, as the stream's futures borrow what it goes over.
    let each: Vec<BoxFuture<'_, String>> = tasks
        .iter()
        .map(|read| described(git, models, working(&read.task.thread_id), read).boxed())
        .collect();
    let lines: Vec<String> = stream::iter(each).buffered(AT_ONCE).collect().await;
    let past = if tasks.len() > TASKS_IN_FULL {
        format!(" (past the newest {TASKS_IN_FULL}, each in short: read_task has the rest)")
    } else {
        String::new()
    };
    format!("Open tasks, newest first{past}:\n{}", lines.join("\n"))
}
