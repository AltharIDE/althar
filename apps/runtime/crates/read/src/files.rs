//! The bytes of the files a thread shows, for the window's viewer (a PDF, a spreadsheet, a video), a piece at a time
//! (packages/runtime/src/read/queries/files.ts): one an agent handed back or the task changed, from its folder here as it
//! is now, or from the commit kept as its folder went (ADR-056); as it was before the task changed it; one on the
//! coordinator's default branch; one sent with a message; and a canvas's. One from the worker its task is on comes with the
//! workers.

use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path, PathBuf};

use althar_git::Git;
use althar_kit::files::real_path;
use althar_rt_place::worktrees::code::code_root_of;
use althar_rt_place::worktrees::diffs::base_of;
use althar_rt_place::worktrees::file_bytes::{HeldFiles, PieceAsked, blob_piece, disk_piece};
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use althar_wire::generated::{FilePiece, FileSide};
use rusqlite::Connection;

use crate::Reading;
use crate::code::{Works, code_roots, is_there, works};
use crate::worktrees::{Worktree, removed, worktrees_of};

fn gone(path: &str) -> ReadError {
    ReadError::not_found("file", path)
}

/// Where a file asked for is, as the record says it.
pub enum Source {
    /// In the task's worktrees, or on the worker its plan says it works on.
    Task {
        worktrees: Vec<Worktree>,
        worker: bool,
    },
    /// Sent with a message, and copied here.
    Sent(PathBuf),
    /// On the coordinator's repositories' default branches, which it changes nothing in.
    Default(Works),
}

/// Whether a task's accepted plan has it work on a worker (`taskWorker`).
fn on_a_worker(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let worker = first(
        connection,
        "SELECT json_extract(parameters, '$.workerId') AS worker_id FROM task_plans
    WHERE state = 'accepted' AND task_id = ?1
    ORDER BY decided_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get::<_, Option<String>>(0),
    )?;
    Ok(worker.flatten().is_some())
}

/// Where a file sent with a message of the thread was copied, by its copy's id: the message's and its place in it.
fn sent(connection: &Connection, thread_id: &str, id: &str) -> Result<PathBuf, ReadError> {
    let (input, position) = id.rsplit_once(':').ok_or_else(|| gone(id))?;
    let position: i64 = position.parse().map_err(|_| gone(id))?;
    let found = first(
        connection,
        "SELECT f.path FROM user_input_files f JOIN user_inputs i ON i.id = f.user_input_id
        WHERE f.user_input_id = ?1 AND f.position = ?2 AND i.thread_id = ?3 AND f.kind = 'file'",
        (input, position, thread_id),
        |row| row.get::<_, String>(0),
    )?;
    found.map(PathBuf::from).ok_or_else(|| gone(id))
}

/// Where a file a thread shows is.
pub fn source(
    connection: &Connection,
    reading: &Reading,
    thread_id: &str,
    path: &str,
    side: Option<&FileSide>,
) -> Result<Source, ReadError> {
    if side == Some(&FileSide::Sent) {
        return Ok(Source::Sent(sent(connection, thread_id, path)?));
    }
    let task = first(
        connection,
        "SELECT task_id FROM threads WHERE id = ?1",
        [thread_id],
        |row| row.get::<_, Option<String>>(0),
    )?;
    let task = task.ok_or_else(|| ReadError::not_found("thread", thread_id))?;
    match task {
        Some(task_id) => Ok(Source::Task {
            worktrees: worktrees_of(connection, &reading.instance, &task_id)?,
            worker: on_a_worker(connection, &task_id)?,
        }),
        None if side.is_some() => Err(gone(path)),
        None => Ok(Source::Default(works(connection, reading, thread_id)?)),
    }
}

/// A task's worktree a path is in, and its path there: by its whole path, or as the window names a file of several
/// repositories, under its repository's name.
fn place_in<'a>(worktrees: &'a [Worktree], named: &str) -> Option<(&'a Worktree, String)> {
    let whole = Path::new(named).is_absolute();
    if whole {
        // Windows takes `/` for `\`, and the window names a file with `/` there, as git does.
        let path = if cfg!(windows) {
            named.replace('/', MAIN_SEPARATOR_STR)
        } else {
            named.to_owned()
        };
        return worktrees.iter().find_map(|one| {
            let root = one.path.to_string_lossy();
            let inside = path.strip_prefix(&*root)?.strip_prefix(MAIN_SEPARATOR)?;
            Some((one, inside.replace(MAIN_SEPARATOR, "/")))
        });
    }
    if let [only] = worktrees {
        return Some((only, named.to_owned()));
    }
    let (slug, inside) = named.split_once('/')?;
    let owner = worktrees.iter().find(|one| one.slug == slug)?;
    Some((owner, inside.to_owned()))
}

/// What git and the disk are asked with.
pub struct Asking<'a> {
    pub git: &'a Git,
    pub held: &'a HeldFiles,
}

impl Asking<'_> {
    /// A task's file: as it is now, where its agent works; or as it was where the task's change starts.
    async fn of_task(
        &self,
        worktrees: &[Worktree],
        worker: bool,
        asked: &str,
        before: bool,
        piece: &PieceAsked,
    ) -> Result<FilePiece, ReadError> {
        let Self { git, held } = self;
        let (owner, path) = place_in(worktrees, asked).ok_or_else(|| gone(asked))?;
        let started = owner.base_commit.as_deref();
        if !is_there(&owner.path).await {
            // Its folder went as it finished: what it committed is in the commit kept as it did.
            let left = removed(git, owner).await.ok_or_else(|| gone(asked))?;
            let commit = if before {
                let started = started.ok_or_else(|| gone(asked))?;
                let fork = left.fork(git, started).await;
                fork.unwrap_or_else(|_| started.to_owned())
            } else {
                left.head.clone()
            };
            return blob_piece(git, held, left.root, &commit, &path, piece).await;
        }
        if before {
            let started = started.ok_or_else(|| gone(asked))?;
            let base = base_of(git, &owner.path, owner.base_ref.as_deref(), started).await;
            return blob_piece(git, held, &owner.path, &base, &path, piece).await;
        }
        // Its folder open there may be ahead of the workspace's copy, so what is here is never given for it.
        if worker {
            return Err(ReadError::Owed("a file of a task on a worker"));
        }
        let folder = [owner.path.clone()];
        disk_piece(&owner.path.join(&path), &folder, piece).await
    }

    /// A file sent with a message, where Althar copied it for its agent to read: beneath the folder its agent works in, not
    /// the copy's own, which the agent could put a link in the place of.
    async fn sent(&self, copy: &Path, piece: &PieceAsked) -> Result<FilePiece, ReadError> {
        let named = copy.to_string_lossy();
        let separator = MAIN_SEPARATOR;
        let attachments = format!("{separator}.althar{separator}attachments{separator}");
        let folder = match named.rfind(&attachments) {
            Some(at) => PathBuf::from(named.get(..at).unwrap_or_default()),
            None => copy.parent().unwrap_or(copy).to_owned(),
        };
        disk_piece(copy, &[folder], piece).await
    }

    /// A piece of a file a thread shows.
    pub async fn piece(
        &self,
        source: Source,
        path: &str,
        side: Option<&FileSide>,
        piece: &PieceAsked,
    ) -> Result<FilePiece, ReadError> {
        match source {
            Source::Sent(copy) => self.sent(&copy, piece).await,
            Source::Task { worktrees, worker } => {
                let before = side == Some(&FileSide::Before);
                self.of_task(&worktrees, worker, path, before, piece).await
            }
            Source::Default(works) => {
                let place = code_roots(self.git, works).await;
                let (root, path) = code_root_of(&place, path).ok_or_else(|| gone(path))?;
                let commit = root.commit.as_deref().ok_or_else(|| gone(&path))?;
                blob_piece(self.git, self.held, &root.path, commit, &path, piece).await
            }
        }
    }
}

/// The digest of what a canvas's version opens with.
pub fn canvas_entry(
    connection: &Connection,
    canvas_id: &str,
    number: i64,
) -> Result<String, ReadError> {
    let found = first(
        connection,
        "SELECT entry_sha256 AS digest FROM canvas_versions WHERE canvas_id = ?1 AND number = ?2",
        (canvas_id, number),
        |row| row.get(0),
    )?;
    found.ok_or_else(|| gone(&format!("{canvas_id} v{number}")))
}

/// A piece of a canvas's file, kept in the profile's own store, which no agent writes: one kept elsewhere through a link is
/// followed there.
pub async fn canvas_piece(
    root: &Path,
    file: &Path,
    piece: &PieceAsked,
) -> Result<FilePiece, ReadError> {
    let at = root.to_owned();
    let store = on_disk(move || real_path(&at).unwrap_or(at)).await;
    let store = store.unwrap_or_else(|| root.to_owned());
    let inside = file.strip_prefix(root).unwrap_or(file);
    disk_piece(&store.join(inside), std::slice::from_ref(&store), piece).await
}
