//! Opening a task's files in an editor, of the `launches` area (packages/runtime/src/api/launches.ts): the editors here, and
//! where a task's folder is, and a file in it, which opens here or on the window's own computer. A task's folder that was
//! removed comes back first.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_kit::files::real_path;
use althar_protocol::Caller;
use althar_record::{Ledger, Writing, sql};
use althar_rt_place::worktrees::code::{code_root_of, named_in};
use althar_rt_place::worktrees::on_disk;
use althar_rt_read::Connection;
use althar_rt_read::code::{code_roots, works};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_wire::generated::{
    EditorPlace, ListEditorsItem, OpenCodePayload, OpenInEditorPayload, PlaceInTaskPayload,
    PlaceOfCodePayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;
use althar_words::words;

use crate::commanded::Commanded;
use crate::errors::act_failed;
use crate::{Asked, Editor, OpenAt, Services, lane};

/// Where a path really is, links followed: for one not there yet, its nearest folder that is, and the rest after it. A link
/// to nothing is nowhere.
fn real_of(path: &Path) -> Option<PathBuf> {
    let there = |at: &Path| std::fs::symlink_metadata(at).is_ok();
    let at = path.ancestors().find(|at| there(at))?;
    let rest = path.strip_prefix(at).ok()?;
    let real = real_path(at).ok()?;
    Some(if rest.as_os_str().is_empty() {
        real
    } else {
        real.join(rest)
    })
}

/// A path from a folder, `.` and `..` in it gone (`resolve`): what stands at each step isn't asked, as Node's doesn't.
fn resolved(folder: &Path, path: &str) -> PathBuf {
    althar_git::resolve(folder, path)
}

/// Whether a file is in a folder: not the folder itself, nor out of it.
fn is_inside(folder: &Path, file: &Path) -> bool {
    file != folder && file.starts_with(folder)
}

fn place(folder: &Path, file: Option<&Path>) -> EditorPlace {
    let said = |path: &Path| path.to_string_lossy().into_owned();
    EditorPlace {
        folder: said(folder),
        file: file.map(said),
        extra: Default::default(),
    }
}

/// Whether a task's plan has it on a worker, whose folder isn't on this computer.
fn on_worker(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let plan = "SELECT json_extract(parameters, '$.workerId') FROM task_plans WHERE state = 'accepted' AND task_id = ?1
      ORDER BY decided_at DESC, rowid DESC LIMIT 1";
    let worker: Option<Option<String>> = first(connection, plan, [task_id], |row| row.get(0))?;
    Ok(worker.flatten().is_some())
}

/// A task's folder opens: one removed comes back first, and it is marked opened before anything can remove it again, which
/// holds it back from removal for a day and restarts its wait (`holdingFolder`).
async fn opening(services: &Services, caller: &Caller, task_id: &str) -> Result<(), ActError> {
    let opened = opened(services.ledger.clone(), task_id.to_owned());
    let actor = &caller.identity.actor_id;
    let (back, ()) = services
        .task_folders
        .bring_back_then(task_id, actor, opened)
        .await?;
    if back {
        services.setups.begin(task_id);
    }
    Ok(())
}

async fn opened(ledger: Ledger, task_id: String) -> Result<(), ActError> {
    let write = move |writing: &Writing<'_>| {
        let at = writing.timestamp()?;
        writing.run(
            sql!("UPDATE tasks SET opened_at = ?1 WHERE id = ?2"),
            (at, &task_id),
        )?;
        Ok(())
    };
    ledger.write(None, write).await
}

/// The system's file manager, which shows a file rather than opening it: offered last.
fn file_manager() -> Editor {
    let names = &words().main.processes.file_managers;
    let (id, name) = if cfg!(target_os = "macos") {
        ("finder", "Finder")
    } else if cfg!(windows) {
        ("explorer", names.windows)
    } else {
        ("files", names.linux)
    };
    Editor { id, name }
}

/// `ListEditors`: the editors on this computer, then its file manager.
pub async fn list_editors((services, _, _): Asked<NoPayload>) -> Answered<Vec<ListEditorsItem>> {
    // Nobody is at a workspace's own computer to open one.
    let Some(editors) = &services.editors else {
        return Ok(Vec::new());
    };
    let found = editors.found().await;
    let said = |editor: Editor| ListEditorsItem {
        id: editor.id.to_owned(),
        name: editor.name.to_owned(),
        extra: Default::default(),
    };
    Ok((found.into_iter().chain([file_manager()]).map(said)).collect())
}

/// Opens a place that was found in an editor here; none, and nothing opens.
async fn opens(
    services: &Services,
    editor: String,
    place: Option<EditorPlace>,
    line: Option<f64>,
) -> bool {
    let (Some(editors), Some(EditorPlace { folder, file, .. })) = (&services.editors, place) else {
        return false;
    };
    editors.open(editor, OpenAt { folder, file, line }).await
}

/// `OpenInEditor`: a task's folder, then one of its files where a path is given, as [`place_in_task`] finds them.
pub async fn open_in_editor(asked: Commanded<OpenInEditorPayload>) -> Answered<bool> {
    let failed = asked.failed();
    let OpenInEditorPayload {
        task_id,
        editor,
        path,
        line,
        ..
    } = asked.payload;
    let found = in_task(&asked.services, &asked.caller, task_id, path).await;
    let place = found.map_err(failed)?;
    Ok(opens(&asked.services, editor, place, line.map(f64::from)).await)
}

/// `OpenCode`: a file an agent named, as [`place_of_code`] finds it.
pub async fn open_code(asked: Commanded<OpenCodePayload>) -> Answered<bool> {
    let failed = asked.failed();
    let OpenCodePayload {
        thread_id,
        editor,
        path,
        line,
        ..
    } = asked.payload;
    let found = of_code(&asked.services, &asked.caller, thread_id, path).await;
    let place = found.map_err(failed)?;
    #[expect(clippy::cast_precision_loss, reason = "a line of a file")]
    let line = line.map(|line| line as f64);
    Ok(opens(&asked.services, editor, place, line).await)
}

/// `PlaceInTask`: a task's folder, and one of its files where a path is given: its worktree, or with several the folder that
/// holds them, which its changes' paths start from. None where the task works on a worker, or the path leaves the folder.
pub async fn place_in_task(
    (services, caller, payload): Asked<PlaceInTaskPayload>,
) -> Answered<Option<EditorPlace>> {
    let PlaceInTaskPayload { task_id, path, .. } = payload;
    let found = in_task(&services, &caller, task_id, path).await;
    found.map_err(act_failed("PlaceInTask"))
}

async fn in_task(
    services: &Arc<Services>,
    caller: &Caller,
    task_id: String,
    path: Option<String>,
) -> Result<Option<EditorPlace>, ActError> {
    let (queries, lane) = (&services.queries, lane(caller));
    let id = task_id.clone();
    if queries
        .read(lane, move |connection, _| on_worker(connection, &id))
        .await?
    {
        return Ok(None);
    }
    opening(services, caller, &task_id).await?;
    let id = task_id.clone();
    let worktrees = queries.read(lane, move |connection, reading| {
        let paths = "SELECT path FROM folders WHERE task_id = ?1 AND device_id = ?2 ORDER BY created_at, rowid";
        let device = &reading.instance.device_id;
        rows(connection, paths, [&id, device], |row| row.get::<_, String>(0))
    });
    let worktrees = worktrees.await?;
    let Some(only) = worktrees.first().map(PathBuf::from) else {
        return Err(ActError::not_found("task worktree", task_id));
    };
    let folder = match worktrees.len() {
        1 => only,
        _ => only.parent().map(Path::to_owned).unwrap_or(only),
    };
    let looked = on_disk(move || {
        let folder = real_of(&folder)?;
        let Some(path) = path else {
            return Some(place(&folder, None));
        };
        let file = real_of(&resolved(&folder, &path))?;
        is_inside(&folder, &file).then(|| place(&folder, Some(&file)))
    });
    Ok(looked.await.flatten())
}

/// `PlaceOfCode`: a file an agent named, a task's in its folder, the coordinator's in the person's own checkout of its
/// repository. The folder alone where the file isn't there, as on another branch. None where it names none there.
pub async fn place_of_code(
    (services, caller, payload): Asked<PlaceOfCodePayload>,
) -> Answered<Option<EditorPlace>> {
    let PlaceOfCodePayload {
        thread_id, path, ..
    } = payload;
    let found = of_code(&services, &caller, thread_id, path).await;
    found.map_err(act_failed("PlaceOfCode"))
}

async fn of_code(
    services: &Arc<Services>,
    caller: &Caller,
    thread_id: String,
    asked: String,
) -> Result<Option<EditorPlace>, ActError> {
    let (queries, lane) = (&services.queries, lane(caller));
    let id = thread_id.clone();
    let task = queries.read(lane, move |connection, _| {
        let task = "SELECT task_id FROM threads WHERE id = ?1";
        let task: Option<Option<String>> = first(connection, task, [&id], |row| row.get(0))?;
        let Some(task) = task.flatten() else {
            return Ok(None);
        };
        let away = on_worker(connection, &task)?;
        Ok(Some((task, away)))
    });
    match task.await? {
        Some((_, true)) => return Ok(None),
        Some((task, false)) => opening(services, caller, &task).await?,
        None => {}
    }
    let works = queries.read(Lane::Interactive, move |connection, reading| {
        works(connection, reading, &thread_id)
    });
    let roots = code_roots(&queries.git, works.await?).await;
    let path = named_in(&roots, &asked);
    let Some((root, inside)) = code_root_of(&roots, &path) else {
        return Ok(None);
    };
    let whole = roots.in_task && roots.roots.len() > 1;
    let (folder, path) = if whole {
        let around = root.editor.parent().unwrap_or(&root.editor);
        (around.to_owned(), path)
    } else {
        (root.editor.clone(), inside)
    };
    let looked = on_disk(move || {
        let folder = real_of(&folder)?;
        let file = real_of(&resolved(&folder, &path))?;
        let there = std::fs::symlink_metadata(&file).is_ok();
        is_inside(&folder, &file).then(|| place(&folder, there.then_some(file.as_path())))
    });
    Ok(looked.await.flatten())
}
