//! Removing a task's worktree, whole or not at all (packages/runtime/src/workspace/worktrees/removal.ts).
//!
//! Nothing of a folder is deleted at its place. It is moved aside whole, in one step, to a name beside it that only this
//! gives ([`aside_of`]), and deleted there. So at its place is either all of it, its repository's worktree still, as where
//! Windows won't move it while a file in it is open, or nothing of it; and what is at that name is what a removal chose to
//! delete, whatever is left of it, after a restart too ([`finish_asides`]). `git worktree remove` would delete what it can
//! where the folder is, and forget the worktree all the same: what it left could be anyone's.
//!
//! How [`remove_worktree`] is sure of what it removes: the folder's `.git` is a file that says it is a worktree of the
//! repository it is asked of, and nobody locked it. Any other is git's to refuse, or to remove.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_agents::processes::{clean_up, remove_fully};
use althar_git::worktree_links::{is_locked, is_worktree_of};
use althar_git::{Git, GitFailed};
use althar_kit::files::there;
use althar_kit::js::patterns;

use super::on_disk;

/// How often a folder that should have gone is looked at again, and how long apart: Windows keeps one removed while
/// something has it open until that lets go, as a scanner does in a moment.
const AGAIN: u32 = 15;
const APART: Duration = Duration::from_millis(100);

/// How the name a folder is moved aside to ends.
const ASIDE: &str = ".althar-removed";

/// Where a folder is moved to be deleted: beside it, so the move is one step on one disk, and hidden.
pub fn aside_of(path: &Path) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(ASIDE);
    path.with_file_name(name)
}

/// Whether a name in a folder is one a removal moved a folder aside to.
pub fn is_aside(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    let between = name
        .strip_prefix('.')
        .and_then(|name| name.strip_suffix(ASIDE));
    between.is_some_and(|name| !name.is_empty())
}

/// Why a folder stayed.
#[derive(Debug, thiserror::Error)]
pub enum Stayed {
    #[error(transparent)]
    Git(#[from] GitFailed),
    /// Something of it is there still.
    #[error("{0}")]
    Left(String),
}

/// What is left of a folder that should have gone, for the log to say.
fn left_of(path: &Path) -> String {
    match std::fs::read_dir(path) {
        Ok(entries) => {
            let names = entries.take(5).filter_map(Result::ok);
            let names: Vec<_> = names
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            if names.is_empty() {
                "it is there still, empty".to_owned()
            } else {
                format!("it still has {}", names.join(", "))
            }
        }
        Err(error) => format!("it is there still, and can’t be read: {error}"),
    }
}

/// Fails unless nothing of a folder is left, looked at again over a second and a half.
async fn gone(path: &Path) -> Result<(), Stayed> {
    let path = path.to_owned();
    let looked = on_disk(move || {
        for _ in 0..AGAIN {
            if !there(&path) {
                return Ok(());
            }
            std::thread::sleep(APART);
        }
        if there(&path) {
            Err(left_of(&path))
        } else {
            Ok(())
        }
    });
    let looked = looked.await;
    looked
        .unwrap_or_else(|| Err("it was stopped".to_owned()))
        .map_err(Stayed::Left)
}

/// Deletes a folder, whatever is in it, where it is. Fails unless nothing of it is left.
pub async fn erase(path: &Path) -> Result<(), Stayed> {
    let at = path.to_owned();
    match on_disk(move || remove_fully(&at)).await {
        Some(Ok(())) => gone(path).await,
        Some(Err(failed)) => Err(Stayed::Left(failed.reason)),
        None => Err(Stayed::Left("it was stopped".to_owned())),
    }
}

/// Moves a folder aside, whole, or leaves it whole where it is: tried again over a second and a half, as Windows won't move
/// one while something has a file in it open. One that isn't there is no failure.
async fn set_aside(path: &Path) -> Result<(), Stayed> {
    let path = path.to_owned();
    let moved = on_disk(move || {
        let aside = aside_of(&path);
        let mut tried = 0;
        loop {
            match std::fs::rename(&path, &aside) {
                Ok(()) => return Ok(()),
                Err(_) if !there(&path) => return Ok(()),
                Err(error) if tried == AGAIN => {
                    return Err(format!("it couldn’t be moved aside: {error}"));
                }
                Err(_) => tried += 1,
            }
            std::thread::sleep(APART);
        }
    });
    let moved = moved.await;
    moved
        .unwrap_or_else(|| Err("it was stopped".to_owned()))
        .map_err(Stayed::Left)
}

/// Moves a folder from its place, whole; where it is a worktree of `repository`, git forgets it then, locked or not.
async fn let_aside(git: &Git, path: &Path, repository: Option<&Path>) -> Result<(), Stayed> {
    // What an earlier removal left at that name goes first, else the folder can't be moved there.
    erase(&aside_of(path)).await?;
    set_aside(path).await?;
    if let Some(repository) = repository {
        let named = path.to_string_lossy();
        let forced = ["worktree", "remove", "--force", "--force", &named];
        // Git removes no folder by this: there is none, and one that came there since isn't this worktree.
        let _ = git.git(repository, forced).await;
    }
    Ok(())
}

/// Removes a folder: aside, then deleted there. Where it is a worktree of `repository`, git forgets it once it went from its
/// place, locked or not. Fails unless nothing of it is left.
pub async fn take(git: &Git, path: &Path, repository: Option<&Path>) -> Result<(), Stayed> {
    let_aside(git, path, repository).await?;
    erase(&aside_of(path)).await?;
    gone(path).await
}

patterns! {
    LOCKED = any_case(r"cannot remove a locked working tree");
}

/// Removes a registered worktree, what isn't committed in it with it: its caller has seen to what is worth keeping. It is
/// gone from its place, and its branch free, or it is all there still. What couldn't be deleted of it stays aside, and goes
/// with the next cleanup.
pub async fn remove_worktree(git: &Git, repository: &Path, path: &Path) -> Result<(), Stayed> {
    let (at, root) = (path.to_owned(), repository.to_owned());
    let its_own = on_disk(move || is_worktree_of(&at, &root) && !is_locked(&at));
    if its_own.await == Some(true) {
        let_aside(git, path, Some(repository)).await?;
        if let Err(error) = erase(&aside_of(path)).await {
            tracing::warn!(%error, folder = %path.display(), "Not all of a worktree could be deleted yet, moved aside");
        }
        return Ok(());
    }
    let named = path.to_string_lossy();
    let Err(first) = git.git(repository, ["worktree", "remove", &named]).await else {
        return Ok(());
    };
    if LOCKED.test(&first.stderr) {
        return Err(first.into());
    }
    let forced = ["worktree", "remove", "--force", &named];
    git.git(repository, forced).await?;
    Ok(())
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect()
}

/// Deletes what removals that stopped half way left aside where task folders go: beside each task's worktrees
/// (`<root>/<project>/<task>`) and its reviews' copies (`<root>/<project>/.review/<task>`). Nothing else is touched.
pub async fn finish_asides(root: &Path) {
    let root = root.to_owned();
    let finishing = move || {
        for project in folders_in(&root) {
            let tasks = folders_in(&project).into_iter();
            for task in tasks.chain(folders_in(&project.join(".review"))) {
                for folder in folders_in(&task) {
                    if folder.file_name().is_some_and(is_aside) {
                        clean_up(&folder, "what a removal that stopped half way left");
                    }
                }
            }
        }
    };
    on_disk(finishing).await;
}
