//! A finished task's folders removed (`removeFolders`, packages/runtime/src/workflow/tasks/folderCleanup.ts), once what is in
//! them was looked at under their lock ([`super::held`]).
//!
//! How each removal is sure of what it removes: a worktree goes only once git says it is one of its repository's, at its
//! top, and its last commit is kept under [`KEPT`]; git removes it, and what git leaves of it goes after. A review's copy
//! beside it goes the same way. Another checkout in a worktree's place goes only where the person chose to remove it,
//! told that it can't be read. A copy meant to be read goes whole, as a task's own folder does by hand: what is in both was
//! counted, and said, first. A folder is marked removed only once nothing of it is left, so one Althar stopped halfway
//! through is found again, and its commit kept again.

use std::path::Path;
use std::time::Duration;

use althar_agents::processes::remove_fully;
use althar_domain::AggregateType;
use althar_git::{Git, GitFailed};
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::worktrees::bring_back::KEPT;
use althar_rt_place::worktrees::on_disk;
use althar_rt_place::worktrees::restored::{detached_gone, forget_gone};
use althar_rt_place::worktrees::review_copy::review_copy_of;
use althar_rt_store::ActError;

use super::finished::{Folder, there};
use super::held::is_worktree_of;
use super::words::Why;

/// How often a folder that should have gone is looked at again, and how long apart: Windows keeps one removed while
/// something has it open until that lets go, as a scanner does in a moment.
const AGAIN: u32 = 15;
const APART: Duration = Duration::from_millis(100);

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

/// Removes a folder that isn't a worktree, or one git won't remove: whatever is in it. Fails unless nothing of it is left.
pub(super) async fn erase(path: &Path) -> Result<(), Stayed> {
    let at = path.to_owned();
    match on_disk(move || remove_fully(&at)).await {
        Some(Ok(())) => gone(path).await,
        Some(Err(failed)) => Err(Stayed::Left(failed.reason)),
        None => Err(Stayed::Left("it was stopped".to_owned())),
    }
}

/// Removes a worktree, or, where git won't, whatever is in its folder. Fails unless nothing of it is left.
async fn remove_worktree(git: &Git, repository: &Path, path: &Path) -> Result<(), Stayed> {
    let named = path.to_string_lossy();
    let forced = ["worktree", "remove", "--force", "--force", &named];
    let first = match git.git(repository, forced).await {
        // Git can say it went and leave some of it, too.
        Ok(_) => gone(path).await,
        Err(failed) => Err(failed.into()),
    };
    let Err(first) = first else {
        return Ok(());
    };
    erase(path)
        .await
        .map_err(|stayed| Stayed::Left(format!("{stayed}; first, {first}")))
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
    if !folder.writes {
        return erase(&folder.path).await;
    }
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
    if its_own {
        remove_worktree(git, &folder.repository, &folder.path).await?;
    } else {
        erase(&folder.path).await?;
    }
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
        return remove_worktree(git, &folder.repository, &copy).await;
    }
    if unreadable {
        return erase(&copy).await;
    }
    let not = "the copy its reviews read isn’t a worktree any more".to_owned();
    Err(Stayed::Left(not))
}

/// Has git forget the worktree there, where it didn't as it went: that one alone, where the TypeScript prunes every one whose
/// folder isn't there now.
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
