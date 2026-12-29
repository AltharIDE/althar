//! What the store has for a task's lead's brief, and which brief it is: an artifact's own chat's, a chat's with no project,
//! an aside's, or a lead's whole one.

use althar_record::json::Json;
use althar_record::rusqlite::{Connection, params};
use althar_rt_place::errands::{LinesOf, lines};
use althar_rt_place::instructions;
use althar_rt_place::roles::with_role;
use althar_rt_place::task_kinds::{quick_in, started_at_once_in};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use crate::briefs::aside_state;
use crate::briefs::parts::{notes, thread_so_far};
use crate::briefs::quick::{Canvas, Quick};
use crate::siblings::{Sibling, siblings_of};
use crate::state::thread::{TaskThread, Why};

/// Which brief a task's session gets, with what the store has for it.
pub enum Kind {
    Artifact(Option<Canvas>, Quick),
    Chat(Quick),
    Aside {
        errands: Vec<String>,
        brought: bool,
        read: Quick,
    },
    Lead(Box<Lead>),
}

/// One of the project's repositories the task doesn't change, which it may read where the person keeps it.
pub struct Other {
    pub name: String,
    pub path: String,
}

/// A branch's pull request, and where its host last saw its head, else what Althar pushed.
pub struct Change {
    pub url: String,
    pub at: Option<String>,
}

/// A quick task is for trying something out, and nothing of it leaves this computer until the person has it made a change;
/// its worktrees have no branch until its lead changes the repository (DEV-96).
pub struct QuickTask {
    pub quick: bool,
    /// On Scratch: an aside.
    pub scratch: bool,
    /// Started at once, not by the person as an aside.
    pub started: bool,
}

/// A helper of the task's (ADR-087): at work, or done and kept.
pub struct TaskHelper {
    pub id: String,
    pub name: String,
    pub working: bool,
    pub change: Option<String>,
    pub copy: bool,
    pub asks: i64,
    /// The worktree whose scratch folder keeps its answers.
    pub scratch: Option<String>,
}

/// What the store has for a lead's whole brief.
pub struct Lead {
    pub others: Vec<Other>,
    /// Its plan's entries: how each stands, and what it says.
    pub plan: Vec<(String, String)>,
    /// Whether the task, or else its project, has its lead resolve conflicts on its own, as they do unless the person
    /// turned it off: then Althar pushes that merge (ADR-030).
    pub resolves: bool,
    /// Each repository's pull request, where its branch has one.
    pub changes: Vec<Option<Change>>,
    pub quick: QuickTask,
    /// Whether its project's rules push what the lead commits on their own as its turn ends, or leave it to the person
    /// (ADR-072).
    pub pushes: bool,
    pub settled: bool,
    pub errands: Vec<String>,
    pub siblings: Vec<Sibling>,
    pub persons: Option<String>,
    pub notes: Option<String>,
    pub helpers: Vec<TaskHelper>,
    pub so_far: Vec<String>,
}

fn canvas_of(connection: &Connection, canvas_id: &str) -> Result<Option<Canvas>, ReadError> {
    first(
        connection,
        "SELECT c.name, v.title, v.kind, v.number AS version FROM canvases c
      JOIN canvas_versions v ON v.canvas_id = c.id AND v.number = (SELECT max(number) FROM canvas_versions WHERE canvas_id = c.id)
      WHERE c.id = ?1",
        [canvas_id],
        |row| {
            Ok(Canvas {
                id: canvas_id.to_owned(),
                name: row.get(0)?,
                title: row.get(1)?,
                kind: row.get(2)?,
                version: row.get(3)?,
            })
        },
    )
}

/// A quick chat's own thread, where a fresh session carries it on.
fn own_thread(
    connection: &Connection,
    thread: &TaskThread,
    replayed: bool,
) -> Result<Vec<String>, ReadError> {
    if replayed {
        thread_so_far(connection, &thread.thread_id)
    } else {
        Ok(Vec::new())
    }
}

/// Which brief a task's session gets; a lead's whole one, without its thread, where nothing is `replayed`.
pub fn kind_of(
    connection: &Connection,
    device_id: &str,
    thread: &TaskThread,
    why: &Why,
    replayed: bool,
) -> Result<Kind, ReadError> {
    let (task_id, project_id) = (thread.task_id.as_str(), thread.project_id.as_str());
    let task: Option<(bool, Option<String>, String)> = first(
        connection,
        "SELECT k.artifact_chat, k.artifact_canvas_id, p.kind FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let (artifact, canvas_id, project_kind) = task.unwrap_or_default();
    let persons = || instructions::in_brief(connection, project_id);
    // An artifact's own chat is about its artifact, never a task's work, nor an aside of the coordinator's.
    if artifact {
        let canvas = match &canvas_id {
            None => None,
            Some(canvas_id) => canvas_of(connection, canvas_id)?,
        };
        let read = Quick {
            persons: persons()?,
            notes: notes(connection, project_id)?,
            so_far: own_thread(connection, thread, *why != Why::Start)?,
        };
        return Ok(Kind::Artifact(canvas, read));
    }
    // A chat with no project, on the person's own computer, is only ever a chat: it has no project to brief it on.
    if project_kind == "computer" {
        let read = Quick {
            persons: persons()?,
            notes: None,
            so_far: own_thread(
                connection,
                thread,
                !matches!(why, Why::Start | Why::Compaction),
            )?,
        };
        return Ok(Kind::Chat(read));
    }
    // An aside the person started, still one, is briefed lightly: a quick word, not a task's work.
    let aside = aside_state(connection, task_id)?;
    if replayed && aside.aside {
        let brought = *why == Why::Start && aside.brought;
        let replayed = brought || !matches!(why, Why::Start | Why::Compaction);
        return Ok(Kind::Aside {
            errands: lines(
                connection,
                LinesOf::Task {
                    project: project_id,
                    task: task_id,
                },
            )?,
            brought,
            read: Quick {
                persons: persons()?,
                notes: notes(connection, project_id)?,
                so_far: own_thread(connection, thread, replayed)?,
            },
        });
    }
    let lead = lead_of(
        connection,
        device_id,
        thread,
        replayed && *why != Why::Compaction,
    )?;
    Ok(Kind::Lead(Box::new(lead)))
}

/// The project's repositories the task doesn't change.
fn others_of(
    connection: &Connection,
    device_id: &str,
    thread: &TaskThread,
) -> Result<Vec<Other>, ReadError> {
    rows(
        connection,
        "SELECT b.display_name AS name, b.role, l.path FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
      WHERE b.project_id = ?1 AND b.detached_at IS NULL
        AND b.id NOT IN (SELECT w.binding_id FROM folders w WHERE w.task_id = ?3)
      ORDER BY b.created_at, b.rowid",
        params![thread.project_id, device_id, thread.task_id],
        |row| {
            let (name, role): (String, String) = (row.get(0)?, row.get(1)?);
            Ok(Other {
                name: with_role(&name, &role),
                path: row.get(2)?,
            })
        },
    )
}

/// Its plan's entries, as its newest plan's card has them.
fn plan_of(connection: &Connection, thread_id: &str) -> Result<Vec<(String, String)>, ReadError> {
    let plan: Option<String> = first(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'plan' ORDER BY sequence DESC LIMIT 1",
        [thread_id],
        |row| row.get(0),
    )?;
    let Some(plan) = plan else {
        return Ok(Vec::new());
    };
    let plan = Json::parse(&plan).map_err(|error| ReadError::unreadable("a plan", error))?;
    let Some(Json::List(entries)) = plan.get("entries") else {
        return Ok(Vec::new());
    };
    let text = |entry: &Json, key: &str| entry.text_of(key).unwrap_or_default().to_owned();
    Ok((entries.iter())
        .map(|entry| (text(entry, "status"), text(entry, "content")))
        .collect())
}

/// Each repository's pull request, where its branch has one.
fn changes_of(
    connection: &Connection,
    thread: &TaskThread,
) -> Result<Vec<Option<Change>>, ReadError> {
    let change = |worktree: &str| {
        first(
            connection,
            "SELECT c.pull_request_url AS url, coalesce(
          (SELECT json_extract(l.snapshot, '$.headSha') FROM external_links l
            WHERE l.task_id = ?1 AND l.kind = 'change' AND l.url = c.pull_request_url),
          c.head_commit) AS at
        FROM repository_changes c JOIN folders w ON w.id = c.folder_id
        WHERE w.task_id = ?1 AND w.path = ?2 AND c.pull_request_url IS NOT NULL
        ORDER BY c.updated_at DESC LIMIT 1",
            params![thread.task_id, worktree],
            |row| {
                Ok(Change {
                    url: row.get(0)?,
                    at: row.get(1)?,
                })
            },
        )
    };
    (thread.repositories.iter())
        .map(|repository| change(&repository.worktree))
        .collect()
}

fn quick_of(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<(QuickTask, bool)>, ReadError> {
    first(
        connection,
        &format!(
            "SELECT {} AS quick, k.shelf, {} AS started, k.state FROM tasks k WHERE k.id = ?1",
            quick_in("k"),
            started_at_once_in("k")
        ),
        [task_id],
        |row| {
            let (quick, started): (Option<bool>, Option<bool>) = (row.get(0)?, row.get(2)?);
            let (shelf, state): (Option<String>, String) = (row.get(1)?, row.get(3)?);
            let quick = QuickTask {
                quick: quick == Some(true),
                scratch: shelf.as_deref() == Some("scratch"),
                started: started == Some(true),
            };
            Ok((quick, state == "done"))
        },
    )
}

/// Its helpers at work (ADR-087): a handed-over lead knows of them, and that their results come as new turns; and those
/// done and kept, which it can ask more, with where each one's last answer is kept whole, as their news said.
fn helpers_of(connection: &Connection, task_id: &str) -> Result<Vec<TaskHelper>, ReadError> {
    rows(
        connection,
        "SELECT h.id, h.name, h.state, w.name AS change, h.copy_path IS NOT NULL AS copy, h.asks,
        (SELECT l.path FROM folders l WHERE l.task_id = h.task_id AND l.access = 'write' AND l.state = 'ready'
          ORDER BY l.created_at LIMIT 1) AS scratch
      FROM helpers h LEFT JOIN folders w ON w.id = h.folder_id
      WHERE h.task_id = ?1 AND (h.state = 'working' OR h.state = 'done' AND h.let_go_at IS NULL)
      ORDER BY h.started_at",
        [task_id],
        |row| {
            Ok(TaskHelper {
                id: row.get(0)?,
                name: row.get(1)?,
                working: row.get::<_, String>(2)? == "working",
                change: row.get(3)?,
                copy: row.get(4)?,
                asks: row.get(5)?,
                scratch: row.get(6)?,
            })
        },
    )
}

/// What the store has for a lead's whole brief; its thread too where it is `replayed`.
fn lead_of(
    connection: &Connection,
    device_id: &str,
    thread: &TaskThread,
    replayed: bool,
) -> Result<Lead, ReadError> {
    let (task_id, project_id) = (thread.task_id.as_str(), thread.project_id.as_str());
    let rules: Option<(Option<bool>, Option<bool>)> = first(
        connection,
        "SELECT coalesce(
        (SELECT resolve_conflicts FROM tasks WHERE id = ?1),
        (SELECT json_extract(rules, '$.resolveConflicts') FROM policies WHERE project_id = ?2 ORDER BY revision DESC LIMIT 1),
        1
      ) AS resolves,
      (SELECT json_extract(rules, '$.pushCommits') FROM policies WHERE project_id = ?2 ORDER BY revision DESC LIMIT 1) AS pushes",
        [task_id, project_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let (resolves, pushes) = rules.unwrap_or_default();
    let (quick, settled) = quick_of(connection, task_id)?.unwrap_or((
        QuickTask {
            quick: false,
            scratch: false,
            started: false,
        },
        false,
    ));
    Ok(Lead {
        others: others_of(connection, device_id, thread)?,
        plan: plan_of(connection, &thread.thread_id)?,
        resolves: resolves == Some(true),
        changes: changes_of(connection, thread)?,
        quick,
        pushes: pushes != Some(false),
        settled,
        errands: lines(
            connection,
            LinesOf::Task {
                project: project_id,
                task: task_id,
            },
        )?,
        siblings: siblings_of(connection, task_id)?,
        persons: instructions::in_brief(connection, project_id)?,
        notes: notes(connection, project_id)?,
        helpers: helpers_of(connection, task_id)?,
        so_far: own_thread(connection, thread, replayed)?,
    })
}
