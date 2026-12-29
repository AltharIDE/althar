//! The finished tasks with a folder here (`candidates`, packages/runtime/src/workflow/tasks/folderCleanup.ts): a worktree
//! still there, or, its worktrees gone, the task's own folder around them, left with something in it. A removed project's
//! too: listed, and held back from the sweep alone.
//!
//! Which folders are a task's is worked out from every folder here, whatever its task and whoever made it, so none is taken
//! that holds, or is in, another's.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use althar_kit::files::there;
use althar_kit::js::date_parse;
use althar_record::rusqlite::Connection;
use althar_rt_place::setups::UNSET;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::FolderKind;

/// How far a folder put back from removal is set up again, short of whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    Owed,
    /// It began: it is under way, or was cut short.
    Begun,
}

/// A folder of a finished task's, still there as the record has it.
#[derive(Clone, Debug)]
pub struct Folder {
    pub id: String,
    pub task_id: String,
    pub project_id: String,
    pub path: PathBuf,
    /// Whether its agents wrote in it, as a worktree of the repository; else a copy they only read.
    pub writes: bool,
    pub repository: PathBuf,
    /// The commit its work started from; none for one from before those were kept.
    pub base_commit: Option<String>,
    /// Put back from removal, and not set up again yet.
    pub coming_back: Option<Again>,
}

/// A task's own folder, around its repositories' worktrees, and the names in it of those still there, and of what a removal
/// that stopped half way left of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskFolder {
    pub path: PathBuf,
    pub own: HashSet<OsString>,
}

/// A finished task with a folder here.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub task_id: String,
    pub thread_id: Option<String>,
    pub project_id: String,
    pub title: String,
    pub project: String,
    pub kind: FolderKind,
    pub settled_at: String,
    /// When its wait runs from, in milliseconds: when it settled, its screen was opened or its folder was, the latest.
    pub clock: i64,
    /// When its folder was last opened from Althar, in milliseconds.
    pub opened: Option<i64>,
    /// Its project was removed from Althar: its folder is held back from the sweep, but listed, and goes on Clean up.
    pub removed: bool,
    /// Its plan has it on a worker, whose work may not have come back into its folder.
    pub on_worker: bool,
    pub folders: Vec<Folder>,
    pub task_folders: Vec<TaskFolder>,
}

struct Task {
    id: String,
    thread_id: Option<String>,
    project_id: String,
    title: String,
    slug: String,
    project: String,
    removed: bool,
    state: String,
    settled_at: String,
    seen_at: Option<String>,
    opened_at: Option<String>,
    review: bool,
    quick: bool,
    on_worker: bool,
}

/// A folder here, or where one was.
struct Place {
    task_id: String,
    path: PathBuf,
    state: String,
    /// Made by Althar, in a place of its own.
    ours: bool,
}

/// What the record says of the finished tasks and every folder here.
pub struct Recorded {
    tasks: Vec<Task>,
    places: Vec<Place>,
    folders: Vec<Folder>,
}

/// Reads it (`k` and `p` are over: settled, or at an end whatever it was at as its project was removed).
pub fn recorded(connection: &Connection, device_id: &str) -> Result<Recorded, ReadError> {
    let tasks = rows(
        connection,
        "SELECT k.id, k.project_id, k.title, k.slug, p.name, p.archived_at IS NOT NULL, k.state,
            COALESCE(k.settled_at, p.archived_at), k.seen_at, k.opened_at,
            EXISTS (SELECT 1 FROM external_links rl WHERE rl.task_id = k.id AND rl.kind = 'review'),
            (coalesce((SELECT json_extract(qp.parameters, '$.here') = 1
                AND coalesce(json_extract(qp.parameters, '$.end'), '') NOT IN ('draft', 'ready', 'none')
              FROM task_plans qp WHERE qp.task_id = k.id AND qp.state IN ('proposed', 'accepted') ORDER BY qp.proposed_at DESC LIMIT 1), 0) = 1
              AND NOT EXISTS (SELECT 1 FROM external_links ql WHERE ql.task_id = k.id AND ql.kind = 'change')),
            (SELECT t.id FROM threads t WHERE t.task_id = k.id AND t.kind = 'task' ORDER BY t.created_at, t.rowid LIMIT 1),
            (SELECT json_extract(parameters, '$.workerId') FROM task_plans WHERE state = 'accepted' AND task_id = k.id
              ORDER BY decided_at DESC, rowid DESC LIMIT 1) IS NOT NULL
          FROM tasks k JOIN projects p ON p.id = k.project_id
          WHERE ((k.state IN ('done', 'abandoned') AND k.settled_at IS NOT NULL) OR p.archived_at IS NOT NULL)
            -- An artifact's own chat keeps its folder while the artifact is there: its canvas's files are drawn there.
            AND NOT (k.artifact_chat = 1 AND EXISTS (SELECT 1 FROM canvases c WHERE c.id = k.artifact_canvas_id AND c.archived_at IS NULL))
            AND (EXISTS (SELECT 1 FROM folders w WHERE w.task_id = k.id AND w.device_id = ?1 AND w.state = 'ready'
                AND w.kind IS NULL AND w.made_by IS NULL)
              -- Its worktrees all gone: its own folder may still be there, left with what its agents wrote beside them.
              OR (EXISTS (SELECT 1 FROM folders w WHERE w.task_id = k.id AND w.device_id = ?1 AND w.kind IS NULL
                  AND w.made_by IS NULL)
                AND NOT EXISTS (SELECT 1 FROM folders o WHERE o.task_id = k.id AND o.device_id = ?1
                  AND o.state != 'cleaned')))
          ORDER BY COALESCE(k.settled_at, p.archived_at) DESC, k.id",
        [device_id],
        |row| {
            Ok(Task {
                id: row.get(0)?,
                project_id: row.get(1)?,
                title: row.get(2)?,
                slug: row.get(3)?,
                project: row.get(4)?,
                removed: row.get(5)?,
                state: row.get(6)?,
                settled_at: row.get(7)?,
                seen_at: row.get(8)?,
                opened_at: row.get(9)?,
                review: row.get(10)?,
                quick: row.get(11)?,
                thread_id: row.get(12)?,
                on_worker: row.get(13)?,
            })
        },
    )?;
    let places = rows(
        connection,
        "SELECT w.task_id, w.path, w.state, (w.kind IS NULL AND w.made_by IS NULL) FROM folders w WHERE w.device_id = ?1",
        [device_id],
        |row| {
            Ok(Place {
                task_id: row.get(0)?,
                path: row.get::<_, String>(1)?.into(),
                state: row.get(2)?,
                ours: row.get(3)?,
            })
        },
    )?;
    let folders = rows(
        connection,
        &format!("SELECT w.id, w.task_id, w.project_id, w.path, w.access = 'write', l.path, w.base_commit,
            w.access = 'write' AND w.cleaned_at IS NOT NULL AND {UNSET}, w.setup IS NOT NULL
          FROM folders w
          JOIN tasks k ON k.id = w.task_id JOIN projects p ON p.id = k.project_id
          JOIN repository_bindings b ON b.id = w.binding_id
          JOIN repository_locations l ON l.binding_id = w.binding_id AND l.device_id = ?1
          WHERE w.device_id = ?1 AND w.state = 'ready' AND w.kind IS NULL
            AND ((k.state IN ('done', 'abandoned') AND k.settled_at IS NOT NULL) OR p.archived_at IS NOT NULL)
            -- A folder another tool made is that tool's to remove, never Althar's.
            AND w.made_by IS NULL
          ORDER BY b.created_at, b.rowid"),
        [device_id],
        |row| {
            Ok(Folder {
                id: row.get(0)?,
                task_id: row.get(1)?,
                project_id: row.get(2)?,
                path: row.get::<_, String>(3)?.into(),
                writes: row.get(4)?,
                repository: row.get::<_, String>(5)?.into(),
                base_commit: row.get(6)?,
                coming_back: match (row.get(7)?, row.get(8)?) {
                    (false, _) => None,
                    (true, false) => Some(Again::Owed),
                    (true, true) => Some(Again::Begun),
                },
            })
        },
    )?;
    Ok(Recorded {
        tasks,
        places,
        folders,
    })
}

/// Whether a path is somewhere in a folder, and not the folder.
fn beneath(path: &Path, folder: &Path) -> bool {
    path != folder && path.starts_with(folder)
}

/// Whether a folder isn't there because the disk it was on isn't: neither it nor the place Althar keeps every project's
/// folders in, `<place>/<project>/<task>/<repository>`. It is no folder deleted by hand, and comes back with its disk.
fn off_with_its_disk(folder: &Path) -> bool {
    let place = folder.ancestors().nth(3);
    place.is_some_and(|place| !there(place)) && !there(folder)
}

fn kind_of(task: &Task) -> FolderKind {
    match (task.review, task.state.as_str(), task.quick) {
        (true, ..) => FolderKind::Review,
        // One its removed project left unsettled was dropped with it.
        (_, state, _) if state != "done" => FolderKind::Abandoned,
        (.., true) => FolderKind::Done,
        _ => FolderKind::Merged,
    }
}

/// Each of them, the latest settled first. It looks on the disk: never on a thread that answers.
pub fn candidates(recorded: &Recorded) -> Vec<Candidate> {
    let mut places_of: HashMap<&str, Vec<&Place>> = HashMap::new();
    for place in &recorded.places {
        places_of.entry(&place.task_id).or_default().push(place);
    }
    let each = recorded.tasks.iter().filter_map(|task| {
        let its = places_of
            .get(task.id.as_str())
            .map_or(&[][..], Vec::as_slice);
        candidate(recorded, task, its)
    });
    each.collect()
}

fn candidate(recorded: &Recorded, task: &Task, its: &[&Place]) -> Option<Candidate> {
    let places = &recorded.places;
    // A worktree that holds another folder Althar knows, any task's or tool's, isn't cleanup's to erase whole: it stays.
    let holds_another = |folder: &Folder| {
        let in_it = |place: &Place| place.state != "cleaned" && beneath(&place.path, &folder.path);
        places.iter().any(in_it)
    };
    let mine: Vec<Folder> = (recorded.folders.iter())
        .filter(|folder| folder.task_id == task.id && !holds_another(folder))
        .cloned()
        .collect();
    if mine.iter().any(|folder| off_with_its_disk(&folder.path)) {
        return None;
    }
    let mut around: Vec<&Path> = Vec::new();
    for place in its {
        if let Some(parent) = place.path.parent()
            && place.ours
            && matches!(place.state.as_str(), "ready" | "cleaned")
            && !around.contains(&parent)
        {
            around.push(parent);
        }
    }
    let task_folders: Vec<TaskFolder> = around
        .into_iter()
        .filter_map(|path| task_folder(places, task, &mine, path))
        .collect();
    // Its worktrees and its own folder all gone already: nothing of it is here.
    if mine.is_empty() && task_folders.is_empty() {
        return None;
    }
    let at = |time: &Option<String>| time.as_deref().and_then(date_parse);
    let opened = at(&task.opened_at);
    let settled = date_parse(&task.settled_at)?;
    Some(Candidate {
        task_id: task.id.clone(),
        thread_id: task.thread_id.clone(),
        project_id: task.project_id.clone(),
        title: task.title.clone(),
        project: task.project.clone(),
        kind: kind_of(task),
        settled_at: task.settled_at.clone(),
        clock: settled
            .max(at(&task.seen_at).unwrap_or(0))
            .max(opened.unwrap_or(0)),
        opened,
        removed: task.removed,
        on_worker: task.on_worker,
        folders: mine,
        task_folders,
    })
}

/// A folder around a task's worktrees, where it is the task's own: named for it, as Althar makes them, and with nothing
/// else in it, under it or around it.
fn task_folder(places: &[Place], task: &Task, mine: &[Folder], path: &Path) -> Option<TaskFolder> {
    if path.file_name()?.to_str()? != task.slug || !there(path) {
        return None;
    }
    let near: Vec<&Place> = (places.iter())
        .filter(|place| place.path.starts_with(path) || path.starts_with(&place.path))
        .collect();
    let alone = near.iter().all(|place| {
        // A worktree still here only where it is one cleanup asks and removes itself, its repository found here.
        let asked = place.state == "ready" && mine.iter().any(|folder| folder.path == place.path);
        place.task_id == task.id
            && place.ours
            && (place.state == "cleaned" || asked)
            && place.path.parent() == Some(path)
    });
    if !alone {
        return None;
    }
    let ready = near.iter().filter(|place| place.state == "ready");
    Some(TaskFolder {
        path: path.to_owned(),
        own: ready
            .filter_map(|place| place.path.file_name().map(ToOwned::to_owned))
            .collect(),
    })
}
