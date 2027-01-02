//! A task's checkout as it is made (`packages/runtime/src/workspace/projects/projects.ts`: `towardIn`, `hasBranch`,
//! `towardHere`, `startCommitOf`, `prepareWorktree`): the branch it works toward, the commit it starts from as the remote has
//! it now, and its worktree on a branch of its own, or detached for a quick task's.
//!
//! Nothing here writes to a branch or a folder that is there already: git makes the branch and the folder anew, or refuses.

use std::path::{Path, PathBuf};

use althar_domain::ChangeTarget;
use althar_git::forks::on_remote;
use althar_git::{Git, GitFailed};
use althar_kit::js;
use althar_rt_store::{ActError, ReadError};

use super::first_write::make_scratch;
use super::on_disk;
use super::room::Room;
use crate::starts_from::start_of;

/// A repository a project is about, as where a task starts in it is read.
#[derive(Clone, Debug)]
pub struct Binding<'a> {
    pub repository: &'a Path,
    pub base: Option<&'a str>,
    pub change_target: Option<ChangeTarget>,
}

/// A branch as it is named, without `refs/heads/` or the remote it was spelled with: `origin`, `upstream`, or one of
/// `remotes`. One named whole, `refs/heads/origin/topic`, is that branch on the host, word for word, never `topic`.
pub fn branch_name<'a>(named: &'a str, remotes: &[&str]) -> &'a str {
    let trimmed = js::trim(named);
    if let Some(whole) = trimmed.strip_prefix("refs/heads/") {
        return whole;
    }
    let of_a_remote = trimmed.strip_prefix("refs/remotes/").and_then(|rest| {
        let (remote, branch) = rest.split_once('/')?;
        (!remote.is_empty()).then_some(branch)
    });
    let plain = of_a_remote.unwrap_or(trimmed);
    on_remote(plain, remotes).map_or(plain, |on| on.branch)
}

/// The branch a task's work goes into in a repository (ADR-093): the one `asked` for, which is the project's Work toward
/// there where the person said none; none for the default branch of the remote its work starts from (a fork's upstream's,
/// where its work goes there, needn't be the fork's own).
pub async fn toward_in(git: &Git, binding: &Binding<'_>, asked: Option<&str>) -> Option<String> {
    let branch = branch_name(asked.unwrap_or_default(), &[]);
    if branch.is_empty() {
        return None;
    }
    let (base, target) = (binding.base, binding.change_target);
    let start = start_of(git, binding.repository, base, target, None).await;
    (branch != start.base).then(|| branch.to_owned())
}

/// Whether a repository has a branch to work toward: on the remote a task there starts from, fetched now, else here, else
/// on that remote as last fetched, as when it can't be reached or was fetched just before (`fetch` false).
pub async fn has_branch(
    git: &Git,
    repository: &Path,
    branch: &str,
    remote: &str,
    fetch: bool,
) -> bool {
    let named = ["check-ref-format", "--branch", branch];
    if !git.outcome(repository, named).await.is_ok() {
        return false;
    }
    let there = format!("refs/remotes/{remote}/{branch}");
    if fetch && git.fetch_branch(repository, branch, remote).await {
        return git.commit_of(repository, &there).await.is_ok()
            || git.branch_exists(repository, branch).await;
    }
    git.branch_exists(repository, branch).await || git.commit_of(repository, &there).await.is_ok()
}

/// The branch a task works toward, here as a branch of its own, made from the remote's where the clone has none, following
/// it as `git switch` would: what merging here, and looking for conflicts here, go by. Nothing is checked out, and a branch
/// the clone has stays as it is.
pub async fn toward_here(git: &Git, repository: &Path, branch: &str, remote: &str) {
    if git.branch_exists(repository, branch).await {
        return;
    }
    let from = format!("{remote}/{branch}");
    let _ = git
        .git(repository, ["branch", "--track", branch, &from])
        .await;
}

/// The commit a task starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartCommit {
    /// Where it was read, as git names it: `origin/main`, or the branch here.
    pub base_ref: String,
    pub base_commit: String,
    /// The remote was asked for it now.
    pub fetched: bool,
}

/// The commit a task starts from in a repository: its base as the remote has it now, fetched first, falling back to the
/// local branch when the remote can't be reached. Not to be fetched, the remote's as last fetched.
pub async fn start_commit_of(
    git: &Git,
    repository: &Path,
    base: &str,
    from: &str,
    fetch: bool,
) -> Result<StartCommit, GitFailed> {
    let fetched = fetch && git.fetch_branch(repository, base, from).await;
    let remote = format!("{from}/{base}");
    if (fetched || !fetch)
        && let Ok(base_commit) = git.commit_of(repository, &remote).await
    {
        return Ok(StartCommit {
            base_ref: remote,
            base_commit,
            fetched,
        });
    }
    let base_commit = match git.commit_of(repository, base).await {
        Ok(here) => here,
        Err(_) => git.commit_of(repository, &remote).await?,
    };
    Ok(StartCommit {
        base_ref: base.to_owned(),
        base_commit,
        fetched,
    })
}

/// A worktree to be made, and where it starts.
#[derive(Clone, Copy, Debug)]
pub struct Planned<'a> {
    pub repository: &'a Path,
    /// The branch it starts from, on `from`.
    pub base: &'a str,
    pub from: &'a str,
    /// Where it goes, and its branch's name: each the next free one, `-2`, `-3`…, where either is taken.
    pub worktree: &'a Path,
    pub branch: &'a str,
    /// A quick task's has no branch: detached, with a scratch folder git ignores, and its branch's name kept for when its
    /// lead first changes the repository.
    pub plain: bool,
    /// Fetched first; an aside's copy is made from the remote as last fetched, which the coordinator's copies fetch.
    pub fetch: bool,
}

/// A worktree made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub worktree: PathBuf,
    pub branch: String,
    pub start: StartCommit,
    pub plain: bool,
}

/// A path with a number after its last name.
pub(super) fn numbered(path: &Path, n: u32) -> PathBuf {
    let mut named = path.as_os_str().to_owned();
    named.push(format!("-{n}"));
    named.into()
}

/// Whether something is there; what can't be looked at is taken to be.
pub(super) async fn is_there(path: &Path) -> bool {
    let path = path.to_owned();
    on_disk(move || path.exists()).await.unwrap_or(true)
}

/// Adds a task's worktree, from its base as the remote has it now. A branch or folder that already exists, from another
/// project on the same repository or an earlier profile, gets the next free name instead of failing. A disk without the room
/// for it refuses it first (`NoRoom`).
pub async fn prepare_worktree(
    git: &Git,
    room: &Room,
    planned: Planned<'_>,
) -> Result<Made, ActError> {
    let Planned {
        repository,
        plain,
        fetch,
        ..
    } = planned;
    let start = start_commit_of(git, repository, planned.base, planned.from, fetch).await;
    let start = start.map_err(ReadError::from)?;
    let mut branch = planned.branch.to_owned();
    let mut worktree = planned.worktree.to_owned();
    let mut n = 2;
    while git.branch_exists(repository, &branch).await || is_there(&worktree).await {
        branch = format!("{}-{n}", planned.branch);
        worktree = numbered(planned.worktree, n);
        n += 1;
    }
    // Said before git starts, where the disk hasn't the room: never git's own words from halfway through.
    room.for_folder(git, &worktree, repository, &start.base_commit)
        .await
        .map_err(ActError::Refused)?;
    let commit = start.base_commit.as_str();
    if plain {
        let added = git.add_detached_worktree(repository, &worktree, commit);
        added.await.map_err(ReadError::from)?;
        make_scratch(&worktree).await;
    } else {
        let added = git.add_worktree(repository, &worktree, &branch, commit);
        added.await.map_err(ReadError::from)?;
    }
    Ok(Made {
        worktree,
        branch,
        start,
        plain,
    })
}
