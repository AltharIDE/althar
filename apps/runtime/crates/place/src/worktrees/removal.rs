//! Removing a task's worktree (packages/runtime/src/workspace/worktrees/removal.ts).
//!
//! How it is sure of what it removes: git removes it, as a worktree of the repository it is asked of, and refuses a
//! folder that isn't one, and one that is locked. The folder is removed here only where git tried to and the system said
//! it was busy: git had found it to be that worktree by then, having unregistered it or not; and never where it holds a
//! repository of its own.

use std::path::{Path, PathBuf};

use althar_agents::processes::{RemoveFailed, remove_fully};
use althar_git::{Git, GitFailed};
use althar_kit::js::patterns;

use super::restored::forget_gone;

/// Why a worktree wasn't removed.
#[derive(Debug, thiserror::Error)]
pub enum NotRemoved {
    #[error(transparent)]
    Git(#[from] GitFailed),
    /// Something of the folder is still there.
    #[error(transparent)]
    Folder(#[from] RemoveFailed),
}

patterns! {
    LOCKED = any_case(r"cannot remove a locked working tree");
    BUSY = any_case(r"permission denied|resource busy|directory not empty");
    NOT_ONE = any_case(r"is not a working tree");
}

/// Removes a folder with all in it, off the threads that answer: it tries again for a second and a half where it is
/// busy.
pub(crate) async fn remove_folder(path: &Path) -> Result<(), RemoveFailed> {
    let folder: PathBuf = path.to_owned();
    // Not background work: what asked for it waits for it.
    match tokio::task::spawn_blocking(move || remove_fully(&folder)).await {
        Ok(removed) => removed,
        Err(stopped) => Err(RemoveFailed {
            path: path.to_string_lossy().into_owned(),
            reason: stopped.to_string(),
        }),
    }
}

/// Removes a registered worktree, what isn't committed in it with it, preserving locks and retrying a busy Windows folder
/// through the filesystem. Its caller has seen to what is worth keeping.
pub async fn remove_worktree(git: &Git, repository: &Path, path: &Path) -> Result<(), NotRemoved> {
    let named = path.to_string_lossy();
    let Err(first) = git.git(repository, ["worktree", "remove", &named]).await else {
        return Ok(());
    };
    let forced = git
        .git(repository, ["worktree", "remove", "--force", &named])
        .await;
    let Err(forced) = forced else {
        return Ok(());
    };
    let locked = LOCKED.test(&first.stderr) || LOCKED.test(&forced.stderr);
    // Git may unregister the worktree despite failing to delete its folder. The forced attempt then says it isn't a
    // worktree; that is recoverable only after a filesystem failure on the first attempt.
    let partial = BUSY.test(&first.stderr) && NOT_ONE.test(&forced.stderr);
    if locked || !(BUSY.test(&forced.stderr) || partial) {
        return Err(forced.into());
    }
    // A worktree's `.git` is a file. A folder with a repository of its own is none, whatever was at its place before.
    if path.join(".git").is_dir() {
        return Err(forced.into());
    }
    remove_folder(path).await?;
    // The record of this one alone, where the TypeScript prunes every worktree whose folder isn't there now (`restored`).
    forget_gone(git, repository, path, None).await?;
    Ok(())
}
