//! A worktree whose folder is gone, put back at its path (`restoreWorktree`, `restoreDetachedWorktree`,
//! packages/runtime/src/kit/git/git.ts).
//!
//! The TypeScript has git prune first, which forgets every worktree of the repository whose folder isn't there now: one of
//! the person's on a disk that isn't plugged in, or a task's moved for a while. What only its record holds goes with it, as
//! the commits of a detached head and what was staged, and the folder can't be opened as it comes back. Here git forgets
//! the one record in the way, and no other; one that is locked it keeps, and says so as it refuses to add the worktree.

use std::path::Path;

use althar_git::{Git, GitFailed};
use althar_kit::files::real_path;

use super::on_disk;

/// Whether two paths name one place, whose last folder may be gone.
fn same_place(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| {
        let folder = real_path(path.parent()?).ok()?;
        Some(folder.join(path.file_name()?))
    };
    one == other || real(one).is_some_and(|one| Some(one) == real(other))
}

/// The worktrees git lists, but the repository's own, each with the branch it is on.
fn listed(said: &str) -> Vec<(String, Option<String>)> {
    let mut all: Vec<(String, Option<String>)> = Vec::new();
    for line in said.split('\n') {
        if let Some(path) = line.strip_prefix("worktree ") {
            all.push((path.to_owned(), None));
        } else if let (Some(branch), Some((_, on))) =
            (line.strip_prefix("branch refs/heads/"), all.last_mut())
        {
            *on = Some(branch.to_owned());
        }
    }
    all.into_iter().skip(1).collect()
}

/// The commit git's record of the worktree at `path`, whose folder is gone, has its head at, where it was on no branch: once
/// git forgets it, nothing else holds that commit.
pub async fn detached_gone(
    git: &Git,
    repository: &Path,
    path: &Path,
) -> Result<Option<String>, GitFailed> {
    let said = (git.git(repository, ["worktree", "list", "--porcelain"])).await?;
    let at = path.to_owned();
    let head = on_disk(move || {
        let this = said.split("\n\n").skip(1).find(|one| {
            let place = one.lines().find_map(|line| line.strip_prefix("worktree "));
            place.is_some_and(|place| same_place(Path::new(place), &at))
        })?;
        let head = this.lines().find_map(|line| line.strip_prefix("HEAD "))?;
        let detached = this.lines().any(|line| line == "detached");
        detached.then(|| head.to_owned())
    });
    Ok(head.await.flatten())
}

/// Has git forget the worktree at `path`, and the one on `branch`, where their folders are gone: their records alone, what
/// stands on the disk never.
pub async fn forget_gone(
    git: &Git,
    repository: &Path,
    path: &Path,
    branch: Option<&str>,
) -> Result<(), GitFailed> {
    let said = (git.git(repository, ["worktree", "list", "--porcelain"])).await?;
    let (at, branch) = (path.to_owned(), branch.map(str::to_owned));
    let in_the_way = on_disk(move || {
        let of_this = |(place, on): &(String, Option<String>)| {
            same_place(Path::new(place), &at) || (branch.is_some() && *on == branch)
        };
        let gone = |one: &(String, _)| std::fs::symlink_metadata(&one.0).is_err();
        let all = listed(&said).into_iter();
        all.filter(|one| of_this(one) && gone(one))
            .collect::<Vec<_>>()
    });
    for (place, _) in in_the_way.await.unwrap_or_default() {
        // Without `--force`: a folder that came back meanwhile is removed only where nothing in it isn't committed, and one
        // that is locked never. Where git won't, it says why as the worktree is added.
        let _ = git.git(repository, ["worktree", "remove", &place]).await;
    }
    Ok(())
}

/// Puts back a worktree whose folder is gone, on the branch it had.
pub async fn restore_worktree(
    git: &Git,
    repository: &Path,
    path: &Path,
    branch: &str,
) -> Result<(), GitFailed> {
    forget_gone(git, repository, path, Some(branch)).await?;
    let path = path.to_string_lossy();
    let args = ["worktree", "add", &path, branch];
    git.git(repository, args).await.map(drop)
}

/// Puts back a worktree whose folder is gone that never had a branch, detached at a commit.
pub async fn restore_detached_worktree(
    git: &Git,
    repository: &Path,
    path: &Path,
    commit: &str,
) -> Result<(), GitFailed> {
    forget_gone(git, repository, path, None).await?;
    let added = git.add_detached_worktree(repository, path, commit);
    added.await.map(drop)
}
