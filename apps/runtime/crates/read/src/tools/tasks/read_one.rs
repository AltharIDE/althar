//! `read_task`: one task whole, in words: where it stands and what it waits for, what it built, its issues, its branches,
//! what each step reported, and its pull requests; for whoever isn't the coordinator, its plan and what its review found too.

use std::path::PathBuf;
use std::sync::Arc;

use althar_rt_place::worktrees::task_findings::{FindingsRows, findings_rows, placed};
use althar_rt_sessions::briefs::news::{end_words, team_of};
use althar_rt_store::ReadError;
use althar_rt_store::evidence::task_shown;
use althar_rt_store::plan_parameters::PlanParameters;
use althar_rt_store::reads::{first, rows};
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Says};
use althar_tools::registry::{Answer, Call};
use althar_wire::generated::{TaskFinding, TaskFindingState};
use serde_json::Value;

use super::pull_requests::pull_requests;
use super::waits::{checkout_wait_words, up_next_words};
use super::{NO_PLAN_YET, Named, Stands, as_settled, standing_of, upper};
use crate::json::{is_true, parse, text, text_or_none};
use crate::standing::facts::Facts;
use crate::tools::others::{Task, no_task, task_of, text as given};
use crate::tools::reading_cards;
use crate::{Connection, Queries, Reading};

/// A folder of the task's here, in a repository.
struct Folder {
    name: String,
    path: String,
    branch: String,
    branched: bool,
    /// What its work goes into, where that isn't the default branch (ADR-093).
    toward: Option<String>,
}

/// What the record says of it, in words but for what git and the agents say.
struct Read {
    task: Task,
    /// What stands before what it built: its place in Up next and what was asked.
    before: Vec<String>,
    folders: Vec<Folder>,
    /// What comes after its branches.
    after: Vec<String>,
    /// What only whoever isn't the coordinator is told.
    lead: Option<ForLead>,
}

struct ForLead {
    own: bool,
    standing: String,
    plan: Option<PlanParameters>,
    found: FindingsRows,
}

/// `read_task`.
pub async fn read_task(
    queries: Queries,
    says: Says,
    named: Arc<dyn Named>,
    call: Call,
) -> Result<Answer, Failure> {
    let Call { input, access } = call;
    let reference = given(&input, "task").unwrap_or_default().to_owned();
    let asked = reference.clone();
    let read = reading_cards(&queries, move |connection, reading| {
        let task = task_of(connection, &access.project_id, &asked)?;
        task.map(|task| read_of(connection, reading, &access, task))
            .transpose()
    });
    let read = read.await.map_err(|error| says.failed(error))?;
    let read = read.ok_or_else(|| no_task(&reference))?;
    let git = &queries.git;
    let mut said = vec![format!("{}: {}", read.task.slug, read.task.title)];
    let mut findings = String::new();
    if let Some(lead) = read.lead {
        let ForLead {
            own,
            standing,
            plan,
            found,
        } = lead;
        let models = named.models().await.map_err(|error| says.failed(error))?;
        let mut lines = Vec::new();
        if own {
            lines.push("This is your own task.".to_owned());
        }
        lines.push(format!("Where it stands: {standing}."));
        if let Some(plan) = plan {
            let team = team_of(&plan, |step| models.with_effort(step));
            lines.push(format!("Its plan: {team}; {}.", end_words(plan.end)));
        }
        lines.push("Its change, what isn't committed included: read_task_diff. Its thread: read_thread with its slug.".to_owned());
        said.push(lines.join("\n"));
        let found = placed(git, found, &[]).await;
        findings = findings_words(found.map_err(|error| says.failed(error))?.findings);
    }
    said.extend(read.before);
    // Each branch's head now: what accepting it merges up to, named back as the head read.
    let mut heads = Vec::new();
    for folder in &read.folders {
        heads.push(match folder.branched {
            true => (git
                .commits_of(&PathBuf::from(&folder.path), &["HEAD"])
                .await)
                .into_iter()
                .next()
                .flatten(),
            false => None,
        });
    }
    let branches = read.folders.iter().zip(&heads);
    let branches: Vec<String> =
        (branches.map(|(folder, head)| folder.words(head.as_deref()))).collect();
    said.push(match (&*branches, &*read.folders) {
        ([words], _) => upper(words),
        _ => (branches.iter().zip(&read.folders))
            .map(|(words, folder)| format!("{}: {words}", folder.name))
            .collect::<Vec<_>>()
            .join("\n"),
    });
    said.extend(read.after);
    said.push(findings);
    said.retain(|words| !words.is_empty());
    Ok(Answer::Text(said.join("\n\n")))
}

fn read_of(
    connection: &Connection,
    reading: &Reading,
    access: &Access,
    task: Task,
) -> Result<Read, ReadError> {
    let now = reading.clock.now_millis();
    let facts = Facts::new(connection, &reading.instance, now, &reading.asked, true);
    let (task_id, coordinator) = (task.id.as_str(), access.role == Role::Coordinator);
    let (state, description): (String, String) = first(
        connection,
        "SELECT state, description FROM tasks WHERE id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?
    .unwrap_or_default();
    let found = as_settled(&state, pull_requests(&facts, task_id).ok());
    let plan: Option<String> = first(
        connection,
        "SELECT parameters FROM task_plans WHERE task_id = ?1 AND state IN ('proposed', 'accepted')
            ORDER BY proposed_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let mut before = Vec::new();
    // A draft with no plan proposed has none to read, and nothing starts it: said plainly, never as "planned".
    if coordinator && state == "draft" && plan.is_none() {
        before.push(format!(
            "Where it stands: {NO_PLAN_YET}. It has no plan, so nothing starts it."
        ));
    }
    let waits = up_next_words(connection, reading, &access.project_id, task_id);
    before.push(waits.unwrap_or_else(|error| {
        tracing::warn!(%error, "Could not read what a task waits for in Up next");
        String::new()
    }));
    before.push(description);
    // What it built, as its lead last said it: what to tell the person it delivered, without reading every round.
    let shown = task_shown(connection, &task.thread_id)?;
    if let Some(built) = shown.built {
        before.push(format!(
            "What it built, as its lead says it now stands:\n{built}"
        ));
    }
    if !shown.unverified.is_empty() {
        let lines = shown.unverified.iter().map(|line| format!("\n- {line}"));
        let lines: String = lines.collect();
        before.push(format!("What its lead couldn't show working:{lines}"));
    }
    before.push(issue_words(connection, task_id)?);
    let mut after = vec![
        stuck_words(connection, task_id)?,
        checkout_wait_words(connection, task_id)?,
    ];
    let results: Vec<String> = rows(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result' ORDER BY sequence",
        [&task.thread_id],
        |row| row.get(0),
    )?;
    after.extend(results.iter().map(|result| result_words(&parse(result))));
    after.push(match &found {
        None => "Pull request: Althar could not read its state just now.".to_owned(),
        Some(found) => found.section_words(),
    });
    let lead = match coordinator {
        true => None,
        false => {
            let run = "SELECT state FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1";
            let run: Option<String> = first(connection, run, [task_id], |row| row.get(0))?;
            let stands = Stands {
                state: &state,
                run: run.as_deref(),
                planned: plan.is_some(),
            };
            Some(ForLead {
                own: access.task_id.as_deref() == Some(task_id),
                standing: standing_of(&stands, found.as_ref()),
                plan: plan.and_then(|plan| serde_json::from_str(&plan).ok()),
                found: findings_rows(connection, task_id, None)?,
            })
        }
    };
    let folders = rows(
        connection,
        "SELECT w.branch, w.path, b.display_name AS name, w.branched_at IS NOT NULL AS branched,
              w.toward AS goes_into
            FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 ORDER BY b.created_at, b.rowid",
        (task_id, &reading.instance.device_id),
        |row| {
            Ok(Folder {
                branch: row.get(0)?,
                path: row.get(1)?,
                name: row.get(2)?,
                branched: row.get(3)?,
                toward: row.get(4)?,
            })
        },
    )?;
    Ok(Read {
        task,
        before,
        folders,
        after,
        lead,
    })
}

impl Folder {
    /// Its branch, or that it has none yet, as a plain task's lead hasn't changed the repository; where it is, where its
    /// head is now, and what its work goes into, where that isn't the default branch.
    fn words(&self, head: Option<&str>) -> String {
        let branch = match self.branched {
            true => format!("branch {}", self.branch),
            false => "no branch yet: its lead has changed nothing in the repository".to_owned(),
        };
        let head = head.map(|head| format!(" Its head is at {head}."));
        let toward = (self.toward.as_ref())
            .map(|toward| format!(" It works toward {toward}, not the default branch."));
        let (head, toward) = (head.unwrap_or_default(), toward.unwrap_or_default());
        format!("{branch}, in {}.{head}{toward}", self.path)
    }
}

/// What a step reported.
fn result_words(result: &Value) -> String {
    let step = text_or_none(result, "step").unwrap_or("step");
    let verdict = match result.get("verdict") {
        None => String::new(),
        Some(verdict) => format!(" ({})", verdict.as_str().unwrap_or("null")),
    };
    format!("{step}{verdict}: {}", text(result, "summary"))
}

/// A task's step stuck on the person, as its card says it, and how the coordinator answers it on their word.
fn stuck_words(connection: &Connection, task_id: &str) -> Result<String, ReadError> {
    let call: Option<String> = first(
        connection,
        "SELECT payload FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'
            ORDER BY created_at DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(call) = call.map(|call| parse(&call)) else {
        return Ok(String::new());
    };
    let who: Vec<&str> = (["agentId", "model"].into_iter())
        .filter_map(|key| text_or_none(&call, key))
        .collect();
    let who = match who.is_empty() {
        true => String::new(),
        false => format!(" ({})", who.join(" on ")),
    };
    let detail = text_or_none(&call, "detail").map(|detail| format!(": {detail}"));
    let (step, why) = (text(&call, "step"), text(&call, "why").replace('_', " "));
    Ok(format!(
        "Its {step} step is stuck, waiting on the person: {why}{who}{}. answer_stuck_step answers its card on their word.",
        detail.unwrap_or_default()
    ))
}

/// Each issue a task came from, where it stands as last seen, whether it does only part of it, and whether Althar moved it
/// to In Progress as the task started.
fn issue_words(connection: &Connection, task_id: &str) -> Result<String, ReadError> {
    let links = rows(
        connection,
        "SELECT id, key, url, snapshot, part_of FROM external_links WHERE task_id = ?1 AND kind = 'issue'
            ORDER BY created_at, rowid",
        [task_id],
        |row| {
            let (key, url): (String, String) = (row.get(1)?, row.get(2)?);
            let snapshot = parse(&row.get::<_, String>(3)?);
            let status = snapshot.get("status");
            let status = status.and_then(|status| text_or_none(status, "name"));
            let status = status.map_or_else(String::new, |status| format!(", {status}"));
            let part = if row.get::<_, i64>(4)? == 1 {
                ", only part of it"
            } else {
                ""
            };
            Ok((
                row.get::<_, String>(0)?,
                format!("Issue: {key}{status}, {url}{part}."),
            ))
        },
    )?;
    let mut said = Vec::new();
    for (id, issue) in links {
        let moved: Option<(String, String)> = first(
            connection,
            "SELECT type, payload FROM record_events WHERE aggregate_type = 'external_link' AND aggregate_id = ?1
                  AND type IN ('external_link.issue_started', 'external_link.issue_start_failed') ORDER BY sequence DESC LIMIT 1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        said.push(match moved.map(|(kind, told)| (kind, parse(&told))) {
            Some((kind, told)) if kind == "external_link.issue_started" => {
                match is_true(&told, "moved") {
                    true => format!(
                        "{issue} Althar moved it to In Progress as the task started: the person needn’t."
                    ),
                    false => issue,
                }
            }
            Some((_, told)) => format!(
                "{issue} Althar couldn’t move it to In Progress as the task started: {}.",
                text(&told, "error")
            ),
            None => issue,
        });
    }
    Ok(said.join(" "))
}

/// What the reviews of a task's latest reviewed run found, as its reviewers named each: open ones first.
fn findings_words(mut findings: Vec<TaskFinding>) -> String {
    if findings.is_empty() {
        return String::new();
    }
    findings.sort_by_key(|finding| match finding.state {
        TaskFindingState::Open => 0,
        TaskFindingState::SetAside => 1,
        TaskFindingState::Fixed => 2,
    });
    let lines = findings.iter().map(|finding| {
        let state = finding.state.as_str().replace('_', " ");
        let title = finding.title.as_ref().unwrap_or(&finding.claim);
        let at = (finding.file.as_ref()).map(|file| match finding.line {
            None => format!(" ({file})"),
            Some(line) => format!(" ({file}:{})", line.get()),
        });
        let severity = finding.severity.as_str();
        format!("\n- {severity}, {state}: {title}{}", at.unwrap_or_default())
    });
    format!("What its review found:{}", lines.collect::<String>())
}
