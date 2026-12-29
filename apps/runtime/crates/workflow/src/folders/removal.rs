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

use std::path::Path;

use althar_domain::AggregateType;
use althar_git::{Git, GitFailed};
use althar_kit::files::there;
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::setups::{Setups, Torn};
use althar_rt_place::worktrees::bring_back::KEPT;
use althar_rt_place::worktrees::on_disk;
use althar_rt_place::worktrees::removal::{Stayed, aside_of, erase, take};
use althar_rt_place::worktrees::restored::{detached_gone, forget_gone};
use althar_rt_place::worktrees::review_copy::review_copy_of;
use althar_rt_store::ActError;

use super::finished::Folder;
use super::held::is_worktree_of;
use super::words::Why;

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
pub(super) async fn remove(
    git: &Git,
    setups: &Setups,
    folder: &Folder,
    unreadable: bool,
) -> Result<(), Stayed> {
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
    if !its_own && !unreadable {
        let not = "it isn’t the worktree that was made there".to_owned();
        return Err(Stayed::Left(not));
    }
    tear_down(git, setups, folder, unreadable).await?;
    if its_own {
        // Its last commit is kept, so its changes still read and it comes back from there; its branch stays.
        keep(git, &folder.path, &kept, unreadable).await?;
    }
    remove_copy(git, folder, &kept, unreadable).await?;
    let repository = its_own.then_some(folder.repository.as_path());
    take(git, &folder.path, repository).await?;
    forget(git, folder).await;
    Ok(())
}

/// Undoes what a folder's setup started outside it, in it, as its repository's teardown says, before it goes: it goes all the
/// same where that fails. A teardown has minutes, and what is in the folder was looked at before it: a file nobody was told
/// of, written there meanwhile, keeps the folder, and is counted the next time it is looked at.
async fn tear_down(
    git: &Git,
    setups: &Setups,
    folder: &Folder,
    unreadable: bool,
) -> Result<(), Stayed> {
    let left = |why: String| Err(Stayed::Left(why));
    let Some(teardown) = setups.teardown_of(&folder.id).await else {
        return Ok(());
    };
    let before = git.uncommitted_files(&folder.path).await;
    if setups.run_teardown(&teardown).await == Torn::Cut {
        return left("Althar stopped as it was torn down".to_owned());
    }
    if unreadable {
        return Ok(());
    }
    let (before, now) = (before?, git.uncommitted_files(&folder.path).await?);
    let new = now.iter().filter(|file| !before.contains(file)).count();
    if new > 0 {
        return left(format!("{new} files changed in it as it was torn down"));
    }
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
