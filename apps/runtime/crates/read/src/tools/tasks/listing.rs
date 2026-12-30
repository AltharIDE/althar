//! `list_tasks`, the newest tasks of the project and where each stands, and `find_tasks`, those that hold what was looked
//! for (`foundWords`, packages/runtime/src/workspace/tasks/search.ts).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use althar_kit::js::{is_space, trim};
use althar_rt_place::worktrees::other_tasks::{Place, change_of, places_of};
use althar_rt_place::worktrees::other_tasks_words::touched_words;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Says};
use althar_tools::registry::{Answer, Call};
use althar_wire::generated::{FoundTask, TaskPhase};
use futures_util::stream::{self, StreamExt};

use super::pull_requests::pull_requests;
use super::{Named, Stands, as_settled, standing_of, upper};
use crate::standing::facts::Facts;
use crate::tools::others::text;
use crate::tools::{reading, reading_cards};
use crate::{Connection, Queries, Reading, search};

/// How many tasks a search finds at most.
const FOUND: i64 = 20;
/// How many of an open task's changed files are named.
const FILES: usize = 6;
/// How many tasks' changes are read at once.
const AT_ONCE: usize = 4;

/// Where a task works, of its folders here.
struct Folder {
    task_id: String,
    open: bool,
    local: bool,
    branch: Option<String>,
}

/// What a lead (or a reviewer) is told of some tasks besides, as the record has it: which is its own, where each works, and
/// the places of the open ones, whose changes git says.
#[derive(Default)]
struct Besides {
    said: Vec<(String, Vec<String>)>,
    open: Vec<(String, Vec<Place>)>,
}

/// Read for whoever isn't the coordinator (`seenByLead`).
fn besides(
    connection: &Connection,
    reading: &Reading,
    access: &Access,
    tasks: &[&str],
) -> Result<Besides, ReadError> {
    let mut besides = Besides::default();
    if access.role == Role::Coordinator || tasks.is_empty() {
        return Ok(besides);
    }
    let device_id = &reading.instance.device_id;
    let folders = rows(
        connection,
        "SELECT w.task_id, k.state, w.kind, w.branch, w.branched_at IS NOT NULL AS branched
            FROM folders w JOIN tasks k ON k.id = w.task_id JOIN repository_bindings b ON b.id = w.binding_id
            WHERE w.task_id IN (SELECT value FROM json_each(?1)) AND w.device_id = ?2 AND w.access = 'write'
            ORDER BY b.created_at, b.rowid",
        (serde_json::Value::from(tasks.to_vec()).to_string(), device_id),
        |row| {
            let (branch, branched): (String, bool) = (row.get(3)?, row.get(4)?);
            Ok(Folder {
                task_id: row.get(0)?,
                open: row.get::<_, String>(1)? == "open",
                local: row.get::<_, Option<String>>(2)?.as_deref() == Some("checkout"),
                branch: branched.then_some(branch),
            })
        },
    )?;
    for task_id in tasks {
        let own: Vec<&Folder> = folders
            .iter()
            .filter(|one| one.task_id == *task_id)
            .collect();
        let mut branches: Vec<&str> = Vec::new();
        for branch in own.iter().filter_map(|one| one.branch.as_deref()) {
            if !branches.contains(&branch) {
                branches.push(branch);
            }
        }
        let mut said = Vec::new();
        if access.task_id.as_deref() == Some(*task_id) {
            said.push("Yours: the task you are on".to_owned());
        }
        said.push(
            match own.iter().any(|one| one.local) {
                _ if own.is_empty() => "no folder here",
                true => "works Local, in the person's checkout",
                false => "works in a worktree",
            }
            .to_owned(),
        );
        said.push(match branches.is_empty() {
            true => "no branch yet".to_owned(),
            false => format!("branch {}", branches.join(", ")),
        });
        besides.said.push(((*task_id).to_owned(), said));
        if own.iter().any(|one| one.open) {
            let places = places_of(connection, device_id, task_id)?;
            besides.open.push(((*task_id).to_owned(), places));
        }
    }
    Ok(besides)
}

impl Besides {
    /// In words, by task, with the files an open one changes now, uncommitted ones too, read from git on its behalf.
    async fn words(self, queries: &Queries) -> HashMap<String, String> {
        let git = &queries.git;
        // Each begun apart from the walk of them, so whoever waits for it may move between threads.
        let reading: Vec<_> = (self.open.iter())
            .map(|(task_id, places)| async move {
                let changed = change_of(git, places).await.map_or_else(
                    |_| "Althar couldn’t read which files it changes just now".to_owned(),
                    |change| touched_words(&change, FILES),
                );
                (task_id.as_str(), changed)
            })
            .collect();
        let mut changed: HashMap<&str, String> =
            stream::iter(reading).buffered(AT_ONCE).collect().await;
        let said = self.said.iter().map(|(task_id, said)| {
            let changed = changed.remove(task_id.as_str());
            let said: Vec<String> = said.iter().cloned().chain(changed).collect();
            (task_id.clone(), format!("  {}.", upper(&said.join("; "))))
        });
        said.collect()
    }
}

/// A task as `list_tasks` reads it.
struct Listed {
    id: String,
    slug: String,
    title: String,
    state: String,
    planned: bool,
    /// The branches it works toward, where they aren't the default (ADR-093).
    toward: Option<String>,
    run: Option<String>,
    unbranched: bool,
    lead: Option<String>,
}

/// The project's newest tasks. Asides stay out; find_tasks and read_task can read one when asked.
fn newest(connection: &Connection, project_id: &str) -> Result<Vec<Listed>, ReadError> {
    rows(
        connection,
        "SELECT k.id, k.slug, k.title, k.state,
              EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state IN ('proposed', 'accepted')) AS planned,
              (SELECT group_concat(DISTINCT w.toward) FROM folders w WHERE w.task_id = k.id AND w.toward IS NOT NULL) AS toward,
              (SELECT r.state FROM runs r WHERE r.task_id = k.id ORDER BY r.created_at DESC LIMIT 1) AS run,
              EXISTS (SELECT 1 FROM folders w WHERE w.task_id = k.id AND w.access = 'write' AND w.branched_at IS NULL) AS unbranched,
              (SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
                WHERE t.task_id = k.id AND t.kind = 'task' ORDER BY s.started_at DESC LIMIT 1) AS lead
            FROM tasks k WHERE k.project_id = ?1 AND NOT coalesce(k.shelf, '') = 'scratch'
            ORDER BY k.created_at DESC LIMIT 50",
        [project_id],
        |row| {
            Ok(Listed {
                id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                state: row.get(3)?,
                planned: row.get(4)?,
                toward: row.get(5)?,
                run: row.get(6)?,
                unbranched: row.get(7)?,
                lead: row.get(8)?,
            })
        },
    )
}

/// Its line, with its pull requests in a few words.
fn listed_words(facts: &Facts<'_>, named: &dyn Named, task: &Listed) -> String {
    let found = as_settled(&task.state, pull_requests(facts, &task.id).ok());
    let stands = Stands {
        state: &task.state,
        run: task.run.as_deref(),
        planned: task.planned,
    };
    let state = standing_of(&stands, found.as_ref());
    // A plain task that hasn't changed the repository has no branch, and nothing to ship.
    let words = match found {
        _ if task.unbranched => "no branch: it has changed nothing in the repository".to_owned(),
        found => found.map(|found| found.list_words()).unwrap_or_default(),
    };
    let words = match words.is_empty() {
        true => words,
        false => format!(" — {words}"),
    };
    let lead = (task.lead.as_ref()).map(|lead| format!(", led by {}", named.agent(lead)));
    let toward = (task.toward.as_ref()).map(|toward| {
        let toward: Vec<&str> = toward.split(',').collect();
        format!(", toward {}", toward.join(" and "))
    });
    let (lead, toward) = (lead.unwrap_or_default(), toward.unwrap_or_default());
    let Listed { slug, title, .. } = task;
    format!("- {slug}: {title} ({state}{lead}{toward}){words}")
}

/// `list_tasks`.
pub async fn list_tasks(
    queries: Queries,
    says: Says,
    named: Arc<dyn Named>,
    call: Call,
) -> Result<Answer, Failure> {
    let access = call.access;
    let read = reading_cards(&queries, move |connection, reading| {
        let tasks = newest(connection, &access.project_id)?;
        let now = reading.clock.now_millis();
        let facts = Facts::new(connection, &reading.instance, now, &reading.asked, true);
        let lines = tasks.iter().map(|task| {
            let line = listed_words(&facts, &*named, task);
            (task.id.clone(), line)
        });
        let lines: Vec<(String, String)> = lines.collect();
        let ids: Vec<&str> = tasks.iter().map(|task| task.id.as_str()).collect();
        Ok((lines, besides(connection, reading, &access, &ids)?))
    });
    let (lines, besides) = read.await.map_err(|error| says.failed(error))?;
    if lines.is_empty() {
        return Ok(Answer::Text("The project has no tasks yet.".to_owned()));
    }
    let mut more = besides.words(&queries).await;
    let lines = lines
        .into_iter()
        .flat_map(|(task_id, line)| std::iter::once(line).chain(more.remove(&task_id)));
    Ok(Answer::Text(lines.collect::<Vec<_>>().join("\n")))
}

/// `find_tasks`: the tasks that hold what was looked for, best first; an aside said to be one.
pub async fn find_tasks(queries: Queries, says: Says, call: Call) -> Result<Answer, Failure> {
    let Call { input, access } = call;
    let sought = text(&input, "text").unwrap_or_default().to_owned();
    if trim(&sought).is_empty() {
        let why = "Say what to look for. list_tasks lists the newest tasks.";
        return Err(Failure::Refused(why.to_owned()));
    }
    let looked = sought.clone();
    let read = reading(&queries, move |connection, reading| {
        let project_id = Some(access.project_id.as_str());
        let found = search::tasks(connection, reading, &looked, project_id, Some(FOUND))?.tasks;
        let ids: Vec<&str> = found.iter().map(|task| task.task_id.as_str()).collect();
        let asides: Vec<String> = rows(
            connection,
            "SELECT k.id FROM tasks k WHERE k.id IN (SELECT value FROM json_each(?1))
                AND coalesce(k.shelf, '') = 'scratch'",
            [serde_json::Value::from(ids.clone()).to_string()],
            |row| row.get(0),
        )?;
        let besides = besides(connection, reading, &access, &ids)?;
        Ok((found, asides, besides))
    });
    let (found, asides, besides) = read.await.map_err(|error| says.failed(error))?;
    let more = besides.words(&queries).await;
    let asides = asides.into_iter().collect();
    Ok(Answer::Text(found_words(&sought, &found, &more, &asides)))
}

/// Where a found task stands, in the coordinator's words.
fn stands_words(task: &FoundTask) -> &'static str {
    match task.phase {
        TaskPhase::Drafting => "drafted, its plan not proposed yet",
        TaskPhase::Planned => "planned, starting soon",
        TaskPhase::Held => "planned, held",
        TaskPhase::Running => "running",
        TaskPhase::Waiting => "waiting on the person",
        TaskPhase::Ready => "ready",
        TaskPhase::Kept => "kept for later",
        TaskPhase::Stopped => "stopped",
        TaskPhase::Settled if task.state == "abandoned" => "abandoned",
        TaskPhase::Settled => "finished",
    }
}

/// Where a found aside stands: never ready or planned, as it waits on no one to be finished.
fn aside_words(task: &FoundTask) -> String {
    let more = match task.phase {
        TaskPhase::Settled => return "an aside, cleared".to_owned(),
        TaskPhase::Running => ", its agent at it",
        TaskPhase::Waiting => ", waiting on the person",
        TaskPhase::Kept => ", kept for later",
        TaskPhase::Stopped => ", stopped",
        _ => "",
    };
    format!("an aside on Scratch, a chat rather than a task{more}")
}

/// Found tasks: a line each, and what matched under it, with what `more` says of it.
pub(super) fn found_words(
    sought: &str,
    tasks: &[FoundTask],
    more: &HashMap<String, String>,
    asides: &HashSet<String>,
) -> String {
    if tasks.is_empty() {
        return format!("No task in this project matches “{}”.", trim(sought));
    }
    let lines = tasks.iter().flat_map(|task| {
        let FoundTask {
            slug,
            title,
            task_id,
            ..
        } = task;
        let stands = match asides.contains(task_id) {
            true => aside_words(task),
            false => stands_words(task).to_owned(),
        };
        let pull = (task.pull_request.as_ref()).map(|pull| format!(", PR {pull}"));
        let pull = pull.unwrap_or_default();
        let matched = task.matched.as_ref().map(|matched| {
            let matched: String = matched.iter().map(|part| part.text.as_str()).collect();
            let words: Vec<&str> = (matched.split(is_space))
                .filter(|word| !word.is_empty())
                .collect();
            format!("  “{}”", words.join(" "))
        });
        let head = format!("- {slug}: {title} ({stands}{pull}; id {task_id})");
        [Some(head), matched, more.get(task_id).cloned()]
    });
    lines.flatten().collect::<Vec<_>>().join("\n")
}
