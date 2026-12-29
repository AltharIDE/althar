//! A finished task's folders removed (`removeFolders`, packages/runtime/src/workflow/tasks/folderCleanup.ts), once what is in
//! them was looked at under their lock ([`super::held`]).
//!
//! How each removal is sure of what it removes: a worktree goes only once git says it is one of its repository's, at its
//! top, and its last commit is kept under [`KEPT`]. A review's copy beside it goes the same way. Another checkout in a
//! worktree's place goes only where the person chose to remove it, told that it can't be read. A copy meant to be read goes
//! whole, as a task's own folder does by hand: what is in both was counted, and said, first.
//!
//! How one that stops half way is finished: nothing of a folder is deleted at its place. It is moved aside whole, in one
//! step, to a name beside it that only this gives ([`aside_of`]), and deleted there. So at its place is either all of it, its
//! repository's worktree still, as where Windows won't move it while a file in it is open, or nothing of it; and what is at
//! that name is what a removal chose to delete, whatever is left of it, after a restart too. The next one deletes it first.
//! What somebody puts at the folder's place since is another folder, and is asked as any is. `git worktree remove` would
//! delete what it can where the folder is, and forget the worktree all the same: what it left could be anyone's. A folder is
//! marked removed only once nothing of it is left, there or aside.

use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_agents::processes::remove_fully;
use althar_domain::AggregateType;
use althar_git::{Git, GitFailed};
use althar_kit::files::there;
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::worktrees::bring_back::KEPT;
use althar_rt_place::worktrees::on_disk;
use althar_rt_place::worktrees::restored::{detached_gone, forget_gone};
use althar_rt_place::worktrees::review_copy::review_copy_of;
use althar_rt_store::ActError;

use super::finished::Folder;
use super::held::is_worktree_of;
use super::words::Why;

/// How often a folder that should have gone is looked at again, and how long apart: Windows keeps one removed while
/// something has it open until that lets go, as a scanner does in a moment.
const AGAIN: u32 = 15;
const APART: Duration = Duration::from_millis(100);

/// Where a folder is moved to be deleted: beside it, so the move is one step on one disk, and hidden.
pub(super) fn aside_of(path: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".althar-removed");
    path.with_file_name(name)
}

/// Why a folder stayed.
#[derive(Debug, thiserror::Error)]
pub(super) enum Stayed {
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
pub(super) async fn erase(path: &Path) -> Result<(), Stayed> {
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

/// Removes a folder: aside, then deleted there. Where it is a worktree of `repository`, git forgets it once it went from its
/// place, locked or not. Fails unless nothing of it is left.
async fn take(git: &Git, path: &Path, repository: Option<&Path>) -> Result<(), Stayed> {
    set_aside(path).await?;
    if let Some(repository) = repository {
        let named = path.to_string_lossy();
        let forced = ["worktree", "remove", "--force", "--force", &named];
        // Git removes no folder by this: there is none, and one that came there since isn't this worktree. What it still
        // knows after, `forget` sees to.
        let _ = git.git(repository, forced).await;
    }
    erase(&aside_of(path)).await?;
    gone(path).await
}

/// Keeps a checkout's last commit under `name`, in the repository it shares its refs with. Fails where it can't, unless it
/// goes `anyway`.
async fn keep(git: &Git, checkout: &Path, name: &str, anyway: bool) -> Result<(), GitFailed> {
    let keeping = async {
        let head = git.commit_of(checkout, "HEAD").await?;
        git.git(checkout, ["update-ref", name, &head]).await?;
        Ok(())
    };
    let kept = keeping.await;
    if anyway { Ok(()) } else { kept }
}

/// Removes a folder's checkout, once its last commit is kept, and the review copy beside it. `unreadable` says the person
/// chose to remove one git can't read, or that isn't what was made there, knowing whatever is in it goes.
pub(super) async fn remove(git: &Git, folder: &Folder, unreadable: bool) -> Result<(), Stayed> {
    // What a removal that stopped half way left of it goes first.
    erase(&aside_of(&folder.path)).await?;
    if !folder.writes {
        return take(git, &folder.path, None).await;
    }
    erase(&aside_of(&review_copy_of(&folder.path))).await?;
    let kept = format!("{KEPT}{}", folder.id);
    if !is_there(&folder.path).await {
        remove_copy(git, folder, &kept, unreadable).await?;
        // Deleted, or moved, by hand: a detached head's commit is only in git's record of it, which goes only once it is
        // kept.
        let head = detached_gone(git, &folder.repository, &folder.path).await;
        if let Ok(Some(head)) = head {
            let keep = ["update-ref", &kept, &head];
            if git.git(&folder.repository, keep).await.is_err() {
                return Ok(());
            }
        }
        forget(git, folder).await;
        return Ok(());
    }
    let its_own = is_worktree_of(git, &folder.repository, &folder.path).await;
    if its_own {
        // Its last commit is kept, so its changes still read and it comes back from there; its branch stays.
        keep(git, &folder.path, &kept, unreadable).await?;
    } else if !unreadable {
        let not = "it isn’t the worktree that was made there".to_owned();
        return Err(Stayed::Left(not));
    }
    remove_copy(git, folder, &kept, unreadable).await?;
    let repository = its_own.then_some(folder.repository.as_path());
    take(git, &folder.path, repository).await?;
    forget(git, folder).await;
    Ok(())
}

async fn is_there(path: &Path) -> bool {
    let path = path.to_owned();
    on_disk(move || there(&path)).await != Some(false)
}

/// Removes what the task's reviews read of a folder, once its own commit is kept.
async fn remove_copy(
    git: &Git,
    folder: &Folder,
    kept: &str,
    unreadable: bool,
) -> Result<(), Stayed> {
    let copy = review_copy_of(&folder.path);
    if !is_there(&copy).await {
        return Ok(());
    }
    if is_worktree_of(git, &folder.repository, &copy).await {
        keep(git, &copy, &format!("{kept}-review"), unreadable).await?;
        return take(git, &copy, Some(&folder.repository)).await;
    }
    if unreadable {
        return take(git, &copy, None).await;
    }
    let not = "the copy its reviews read isn’t a worktree any more".to_owned();
    Err(Stayed::Left(not))
}

/// Has git forget the worktree there, where it didn't as it went: that one alone, never another whose folder isn't there now.
async fn forget(git: &Git, folder: &Folder) {
    // A repository that isn't there now has nothing to forget it in.
    let _ = forget_gone(git, &folder.repository, &folder.path, None).await;
}

/// Removes what a task's reviews read, beside its folder, once their copies went with their folders: the reviewers' evidence.
/// Never where a checkout is still in it.
pub(super) async fn erase_reviews(folder: &Folder) {
    let copy = review_copy_of(&folder.path);
    let Some(reviews) = copy.parent().map(Path::to_owned) else {
        return;
    };
    let at = reviews.clone();
    let holds_one = on_disk(move || {
        let entries = std::fs::read_dir(&at).into_iter().flatten().flatten();
        entries
            .map(|entry| entry.path().join(".git"))
            .any(|git| there(&git))
    });
    if holds_one.await == Some(false) {
        let _ = erase(&reviews).await;
    }
}

/// Marks a folder removed.
pub(super) fn cleaned(
    writing: &Writing<'_>,
    folder: &Folder,
    why: Why,
    bytes: Option<u64>,
    actor_id: &str,
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    let set = set!("folders"; "state" => "cleaned".to_owned(), "cleaned_at" => at);
    let revision = writing.change(&folder.id, &set)?;
    let bytes = bytes.and_then(|bytes| i64::try_from(bytes).ok());
    writing.record(&Fact {
        project_id: Some(&folder.project_id),
        aggregate_type: AggregateType::Folder,
        aggregate_id: &folder.id,
        revision,
        kind: "folder.cleaned",
        payload: fields! { "why" => why.as_str(), "bytes" => bytes.map_or(Json::Null, Json::from) },
        actor_id,
        command_id: None,
    })?;
    Ok(())
}
