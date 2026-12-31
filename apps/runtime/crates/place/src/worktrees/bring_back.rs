//! A finished task's folder, removed to free the disk, brought back when the task needs it (packages/runtime/src/workspace/
//! worktrees/bringBack.ts; ADR-056): before an agent starts on it, before it opens in an editor or runs, and as it is
//! reopened. It comes back at the same path: a change's on its branch, else detached at the commit it was removed at, kept
//! under [`KEPT`]; a quick task's detached where it was. A worktree of Althar's the person deleted by hand comes back the
//! same way, from its branch or where it started; one brought in detached from another tool, which that tool removed, from
//! its last commit, in a folder of Althar's own; a Local task's folder, the person's own checkout, never does.
//!
//! Nothing is removed for it: what stands where a folder goes is taken for it only where git says it is a checkout at its
//! top, and refused otherwise. Git is asked first and the record written after, so a crash between the two leaves a folder
//! that is found put back the next time, and only marked so.

use std::path::{Path, PathBuf};

use althar_domain::AggregateType;
use althar_git::Git;
use althar_kit::background::KeyedLock;
use althar_kit::errors::{ErrorCode, TaskRefusal};
use althar_kit::files::TaskRoot;
use althar_kit::files::real_path;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::content;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use rusqlite::Connection;

use super::first_write::make_scratch;
use super::on_disk;
use super::restored::{restore_detached_worktree, restore_worktree};
use super::room::Room;
use crate::reviewing::{copy_reviewed, review_in};

/// Where a removed folder's last commit is kept, by its folder: what its changes are read from while it is gone, and what it
/// comes back from.
pub const KEPT: &str = "refs/althar/kept/";

/// What the thread says as a task's folder comes back.
pub const BACK_WORDS: &str = "Folder back from its branch";

/// A task's own thread, where what happens to its folder is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskThread {
    pub id: String,
    pub project_id: String,
}

/// The thread a task's folder is spoken of in (`taskThreadOf`).
pub fn task_thread_of(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<TaskThread>, ActError> {
    Ok(first(
        connection,
        "SELECT id, project_id FROM threads WHERE task_id = ?1 AND kind = 'task' ORDER BY created_at, rowid LIMIT 1",
        [task_id],
        |row| {
            Ok(TaskThread {
                id: row.get(0)?,
                project_id: row.get(1)?,
            })
        },
    )?)
}

#[derive(Clone, Debug)]
struct Removed {
    id: String,
    /// Removed to free the disk; else a worktree that stands ready, which only comes back where its folder was deleted by
    /// hand.
    cleaned: bool,
    project_id: String,
    path: PathBuf,
    writes: bool,
    /// Whose pull request a copy to read is of, by its link, where the record says.
    reviewing: Option<String>,
    branch: Option<String>,
    branched: bool,
    base_commit: Option<String>,
    repository: PathBuf,
    /// Another tool made its folder: gone, it comes back in a folder of Althar's own.
    made_elsewhere: bool,
    /// Where a task's worktree of Althar's own goes, under its worktrees: `<project>/<task>/<repository>`.
    own: PathBuf,
    /// An aside brought in from another tool whose copy was never made: made now, as it is first needed, with nothing said.
    unmade: bool,
}

/// A folder as it comes back.
struct Coming {
    of: Removed,
    /// Where it was, where it comes back in a folder of Althar's own instead.
    from: Option<PathBuf>,
}

/// The task's folders on this computer that were removed, or that stand ready in the record, the project's first first.
fn removed(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Removed>, ReadError> {
    let found = rows(
        connection,
        "SELECT w.id, w.state = 'cleaned' AS cleaned, w.project_id, w.path, w.access = 'write' AS writes, w.branch, w.branched_at IS NOT NULL AS branched,
        w.base_commit, l.path AS repository, w.made_by IS NOT NULL AS made_elsewhere, p.slug AS project_slug, k.slug AS task_slug, b.slug AS binding_slug,
        (w.state = 'ready' AND w.cleaned_at IS NULL AND w.made_by IS NULL AND w.branched_at IS NULL
          AND EXISTS (SELECT 1 FROM brought_in i WHERE i.task_id = w.task_id AND i.kind = 'conversation')) AS unmade,
        w.reviewing
      FROM folders w
      JOIN tasks k ON k.id = w.task_id
      JOIN projects p ON p.id = w.project_id
      JOIN repository_bindings b ON b.id = w.binding_id
      JOIN repository_locations l ON l.binding_id = w.binding_id AND l.device_id = ?2
      WHERE w.task_id = ?1 AND w.device_id = ?2
        AND (w.state = 'cleaned' OR (w.state = 'ready' AND w.kind IS NULL))
      ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            let slug = |at: usize| row.get::<_, String>(at);
            Ok(Removed {
                id: row.get(0)?,
                cleaned: row.get(1)?,
                project_id: row.get(2)?,
                path: row.get::<_, String>(3)?.into(),
                writes: row.get(4)?,
                reviewing: row.get("reviewing")?,
                branch: row.get(5)?,
                branched: row.get(6)?,
                base_commit: row.get(7)?,
                repository: row.get::<_, String>(8)?.into(),
                made_elsewhere: row.get(9)?,
                own: Path::new(&slug(10)?).join(slug(11)?).join(slug(12)?),
                unmade: row.get(13)?,
            })
        },
    )?;
    Ok(found)
}

fn refused(why: TaskRefusal) -> ActError {
    ErrorCode::TaskRefused { why }.into()
}

/// What tasks' folders go and come back with.
pub struct Parts {
    pub git: Git,
    pub ledger: Ledger,
    pub instance: Instance,
    /// Where Althar keeps its worktrees.
    pub worktree_root: TaskRoot,
    pub room: Room,
}

/// Tasks' folders, as they go and come back.
pub struct Folders {
    git: Git,
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    worktree_root: TaskRoot,
    room: Room,
    /// A task's folders go and come back one at a time: removing them waits for one coming back, and the other way round.
    held: KeyedLock,
}

impl Folders {
    pub fn new(parts: Parts) -> Self {
        Self {
            git: parts.git,
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            worktree_root: parts.worktree_root,
            room: parts.room,
            held: KeyedLock::new(),
        }
    }

    /// Runs `work` while nothing else removes or brings back the task's folders (`withFolder`).
    pub async fn with_folder<F: Future>(&self, task_id: &str, work: F) -> F::Output {
        self.held.with_lock(task_id, work).await
    }

    /// Brings back a task's removed folders on this device, and says so in its thread: whether any came back. Refused where
    /// nothing is left to bring one back from. The caller begins their setup, which a new lead's first turn waits for.
    pub async fn bring_back(&self, task_id: &str, actor_id: &str) -> Result<bool, ActError> {
        let coming = self.bringing_back(task_id, actor_id);
        self.with_folder(task_id, coming).await
    }

    /// As [`Self::bring_back`], then `then`, before anything can remove the folders again: for what opens them, runs from
    /// them or copies into them to say so first, as the removal asks again under the same lock. Whether any came back, and
    /// what `then` gave.
    pub async fn bring_back_then<T>(
        &self,
        task_id: &str,
        actor_id: &str,
        then: impl Future<Output = Result<T, ActError>>,
    ) -> Result<(bool, T), ActError> {
        let both = async {
            let back = self.bringing_back(task_id, actor_id).await?;
            Ok((back, then.await?))
        };
        self.with_folder(task_id, both).await
    }

    async fn bringing_back(&self, task_id: &str, actor_id: &str) -> Result<bool, ActError> {
        let (device, task) = (self.instance.device_id.clone(), task_id.to_owned());
        let read = move |connection: &Connection| removed(connection, &device, &task);
        let kept = self.reads.run(Lane::Interactive, read).await?;
        let root = self.worktree_root.now();
        let looked = on_disk(move || {
            // Removed to free the disk, or a worktree of Althar's own that stands ready where its folder is gone: deleted by
            // hand, in a file manager or with rm -rf.
            let gone = |one: &Removed| one.cleaned || !one.path.exists();
            let coming = |mut one: Removed| {
                // A folder another tool made and has since removed is that tool's place, never written by Althar: the work
                // comes back in a folder of Althar's own, from its branch, and is Althar's from then on.
                let from = (one.made_elsewhere && !one.path.exists())
                    .then(|| std::mem::replace(&mut one.path, root.join(&one.own)));
                Coming { of: one, from }
            };
            kept.into_iter()
                .filter(gone)
                .map(coming)
                .collect::<Vec<_>>()
        });
        let all = looked.await.unwrap_or_default();
        if all.is_empty() {
            return Ok(false);
        }
        let said = all.iter().any(|one| !one.of.unmade);
        for one in all {
            self.put_back(task_id, &one).await?;
            let actor_id = actor_id.to_owned();
            let write = move |writing: &Writing<'_>| record(writing, &one, &actor_id);
            self.ledger.write(None, write).await?;
        }
        if said {
            let task_id = task_id.to_owned();
            let write = move |writing: &Writing<'_>| say(writing, &task_id);
            self.ledger.write(None, write).await?;
        }
        Ok(true)
    }

    /// Whether a folder is a checkout of its own, at its top: one put back by hand, rather than whatever else came to be
    /// there.
    async fn worktree_at(&self, path: &Path) -> bool {
        let Ok(top) = self.git.git(path, ["rev-parse", "--show-toplevel"]).await else {
            return false;
        };
        let path = path.to_owned();
        // Git says Windows' paths with forward slashes: both read as the file system has them.
        let same = on_disk(move || {
            let (top, path) = (real_path(Path::new(&top)), real_path(&path));
            matches!((top, path), (Ok(top), Ok(path)) if top == path)
        });
        same.await.unwrap_or(false)
    }

    /// Has git put one back, where it isn't there already.
    async fn put_back(&self, task_id: &str, coming: &Coming) -> Result<(), ActError> {
        let one = &coming.of;
        let path = one.path.clone();
        if on_disk(move || path.exists()).await != Some(false) {
            // Put back by hand already, it is only marked so; anything else where it goes is never taken for it, nor removed.
            return if self.worktree_at(&one.path).await {
                Ok(())
            } else {
                Err(refused(TaskRefusal::FolderInWay))
            };
        }
        if !one.writes {
            // A review's copy of the pull request, at the head its lead read: fetched already, and kept in the repository.
            let (task, url) = (task_id.to_owned(), one.reviewing.clone());
            let read = move |connection: &Connection| review_in(connection, &task, url.as_deref());
            let review = self.reads.run(Lane::Interactive, read).await?;
            let review = review
                .ok_or_else(|| refused(TaskRefusal::BranchGone))?
                .reviewed;
            let commits = (review.head.as_str(), review.base_commit.as_str());
            return copy_reviewed((&self.git, &self.room), &one.repository, &one.path, commits)
                .await;
        }
        // Removed by Althar, or detached in a folder another tool made and has since removed: its last commit was kept.
        let kept = if one.cleaned || one.made_elsewhere {
            let kept = format!("{KEPT}{}", one.id);
            self.git.commit_of(&one.repository, &kept).await.ok()
        } else {
            None
        };
        let commit = kept.as_deref().or(one.base_commit.as_deref());
        let branch = one.branch.as_deref().filter(|_| one.branched);
        // Said before git starts, where the disk hasn't the room to put it back: never git's own words from halfway through.
        let from = branch.or(commit).unwrap_or("HEAD");
        self.room
            .for_folder(&self.git, &one.path, &one.repository, from)
            .await
            .map_err(ActError::Refused)?;
        if let Some(branch) = branch
            && self.git.branch_exists(&one.repository, branch).await
        {
            let restored = restore_worktree(&self.git, &one.repository, &one.path, branch);
            restored.await.map_err(ReadError::from)?;
            return Ok(());
        }
        // Deleted by hand, nothing kept its last commit: with its branch gone too, its work is.
        let commit = commit.filter(|_| one.cleaned || !one.branched);
        let commit = commit.ok_or_else(|| refused(TaskRefusal::BranchGone))?;
        let restored = restore_detached_worktree(&self.git, &one.repository, &one.path, commit);
        restored.await.map_err(ReadError::from)?;
        if !one.branched {
            make_scratch(&one.path).await;
        }
        Ok(())
    }
}

/// Records one put back. It is set up again, as a new one is: until it is, its task is said to be bringing its folder back,
/// and nothing removes it again. One deleted by hand is marked gone as of now, as one removed is, for both. A review's copy has
/// nothing to set up.
fn record(writing: &Writing<'_>, coming: &Coming, actor_id: &str) -> Result<(), ActError> {
    let one = &coming.of;
    let path = one.path.to_string_lossy().into_owned();
    let from = coming.from.as_deref().map(Path::to_string_lossy);
    let mut set = set!("folders"; "state" => "ready".to_owned());
    if !one.writes {
        set = set.with("cleaned_at", None::<String>);
    } else {
        set = set.with("setup", None::<String>);
        if !(one.cleaned || one.unmade) {
            set = set.with("cleaned_at", writing.timestamp()?);
        }
    }
    if from.is_some() {
        set = set
            .with("path", path.clone())
            .with("made_by", None::<String>);
    }
    let revision = writing.change(&one.id, &set)?;
    writing.record(&Fact {
        project_id: Some(&one.project_id),
        aggregate_type: AggregateType::Folder,
        aggregate_id: &one.id,
        revision,
        kind: "folder.restored",
        payload: fields! {
            "removed" => one.cleaned, "from" if from.as_deref(), "path" if from.as_ref().map(|_| path.as_str())
        },
        actor_id,
        command_id: None,
    })?;
    Ok(())
}

/// Says in the task's thread that its folder is back, as a line across it.
fn say(writing: &Writing<'_>, task_id: &str) -> Result<(), ActError> {
    let thread = writing.read(|connection| task_thread_of(connection, task_id))?;
    let Some(thread) = thread else {
        return Ok(());
    };
    let content = content!(Notice;
        "source" => "runtime", "severity" => "info", "title" => BACK_WORDS, "description" => None::<String>, "role" => "folder"
    );
    let place = At::of(&thread.project_id, &thread.id);
    add_item(writing, &place, &content)?;
    Ok(())
}
