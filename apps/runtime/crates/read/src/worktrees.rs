//! A task's worktrees on this device, and what git says of one its folder is gone from
//! (packages/runtime/src/read/queries/worktrees.ts). What the TypeScript keeps of each worktree between looks, for its
//! cards, comes with the cards worked out whole.

use std::path::{Path, PathBuf};

use althar_git::{Git, GitFailed, GitFailure};
use althar_rt_place::worktrees::diffs::file_diff;
use althar_rt_store::{Instance, ReadError, reads};
use althar_wire::generated::FileDiff;
use rusqlite::Connection;

/// The commit kept of a task's branch as its folder is removed (`KEPT`, workspace/worktrees/bringBack.ts), by the folder.
pub const KEPT: &str = "refs/althar/kept/";

/// A task's worktree here, for one of the repositories it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub slug: String,
    pub name: String,
    pub path: PathBuf,
    pub branch: String,
    pub base_ref: Option<String>,
    pub base_commit: Option<String>,
    /// Its repository's root here.
    pub root: Option<PathBuf>,
    pub folder_id: String,
    pub state: String,
}

/// A task's worktrees on this device, one per repository it changes, the project's first first.
pub fn worktrees_of(
    connection: &Connection,
    instance: &Instance,
    task_id: &str,
) -> Result<Vec<Worktree>, ReadError> {
    reads::rows(
        connection,
        "SELECT b.slug, b.display_name AS name, w.path, w.branch, w.base_ref, w.base_commit, l.path AS root, w.id AS folder_id, w.state
        FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
        WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' ORDER BY b.created_at, b.rowid",
        [task_id, &instance.device_id],
        |row| {
            Ok(Worktree {
                slug: row.get(0)?,
                name: row.get(1)?,
                path: row.get::<_, String>(2)?.into(),
                branch: row.get(3)?,
                base_ref: row.get(4)?,
                base_commit: row.get(5)?,
                root: row.get::<_, Option<String>>(6)?.map(PathBuf::from),
                folder_id: row.get(7)?,
                state: row.get(8)?,
            })
        },
    )
}

/// Where a task's change starts, as `base_of` has it: where its head meets its default branch, or where its worktree
/// started when they never meet, or the default branch isn't known here. Where it started after they meet, as a branch for
/// its next pull request starts from the default branch as its host has it, newer than here (ADR-034), from there. An error
/// where git can't tell.
pub async fn fork_of(
    git: &Git,
    cwd: &Path,
    head: &str,
    base: Option<&str>,
    started: &str,
) -> Result<String, GitFailed> {
    let Some(base) = base else {
        return Ok(started.to_owned());
    };
    let args = ["merge-base", base, head];
    let met = git.outcome(cwd, args).await;
    match met.code {
        0 => {}
        1 => return Ok(started.to_owned()),
        // A failure of git's that says nothing.
        code => {
            return Err(GitFailed::from(GitFailure {
                args: args.map(str::to_owned).to_vec(),
                cwd: cwd.to_owned(),
                stderr: format!("exit {code}"),
                ..GitFailure::default()
            }));
        }
    }
    if met.stdout == started {
        return Ok(met.stdout);
    }
    let before = ["merge-base", "--is-ancestor", &met.stdout, started];
    let before = git.outcome(cwd, before).await;
    let on = ["merge-base", "--is-ancestor", started, head];
    let on = git.outcome(cwd, on).await;
    if !before.is_ok() {
        return Ok(met.stdout);
    }
    if on.is_ok() {
        return Ok(started.to_owned());
    }
    // Started on a squash-merge's commit, its head still on the history that commit replaced: counted from the commit there
    // that holds what it started from, so only what came after shows, as its pull request has it.
    let same = git.same_work_on(cwd, started, head, &[base]).await;
    Ok(same.map_or(met.stdout, |same| same.from))
}

/// What is left in its repository of a worktree whose folder was removed as its task finished (ADR-056).
pub struct Removed<'a> {
    pub root: &'a Path,
    /// The commit kept as its folder went, or its branch's.
    pub head: String,
    /// The branch it started from, as it is here.
    base: Option<String>,
}

/// What is left of a worktree whose folder is gone; none where it wasn't Althar that removed it, or nothing is.
pub async fn removed<'a>(git: &Git, worktree: &'a Worktree) -> Option<Removed<'a>> {
    let root = worktree
        .root
        .as_deref()
        .filter(|_| worktree.state == "cleaned")?;
    let kept = format!("{KEPT}{}", worktree.folder_id);
    let branch = format!("refs/heads/{}", worktree.branch);
    let base = worktree.base_ref.as_deref().unwrap_or_default();
    let found = git.commits_of(root, &[&kept, &branch, base]).await;
    let mut found = found.into_iter();
    let (kept, branch) = (found.next().flatten(), found.next().flatten());
    Some(Removed {
        root,
        head: kept.or(branch)?,
        base: found.next().flatten(),
    })
}

impl Removed<'_> {
    /// Where its change starts.
    pub async fn fork(&self, git: &Git, started: &str) -> Result<String, GitFailed> {
        fork_of(git, self.root, &self.head, self.base.as_deref(), started).await
    }
}

/// One file's diff for a task whose folder was removed, read in its repository.
pub async fn removed_diff(
    git: &Git,
    worktree: &Worktree,
    started: &str,
    path: &str,
) -> Result<FileDiff, ReadError> {
    let Some(left) = removed(git, worktree).await else {
        return Err(ReadError::not_found("task’s worktree", &worktree.folder_id));
    };
    let fork = left.fork(git, started).await?;
    file_diff(git, left.root, &fork, path, Some(&left.head)).await
}
