//! What of a finished task's folders would be lost with them, and what they take (`lostWith`, `sizeOfAll`,
//! packages/runtime/src/workflow/tasks/folderCleanup.ts).
//!
//! What is asked of git is asked of the folder itself, and only where it is what the record says: a worktree of its own
//! repository's, or a copy made to read. Where another checkout stands in its place, or git would answer for a folder above
//! it, nothing git says of it is taken for its own: it is held as one that can't be read, and goes only by hand.

use std::path::{Path, PathBuf};

use althar_git::Git;
use althar_git::environment::is_read_copy;
use althar_kit::files::{owned_bytes, real_path, there};
use althar_rt_place::worktrees::on_disk;
use althar_rt_place::worktrees::removal::aside_of;
use althar_rt_place::worktrees::review_copy::review_copy_of;
use althar_rt_store::evidence::{Handed, handed_as};
use althar_wire::generated::{FolderHeld, FolderHold};

use super::finished::{Candidate, Folder};
use super::own_files::files_of_its_own;

/// What would be lost with a folder, the gravest first: files not committed, then commits that are nowhere else, then what
/// git can't read. Commits on its branch aren't: they stay there, and its last one is kept.
const GRAVITY: [FolderHold; 3] = [
    FolderHold::Uncommitted,
    FolderHold::Unpushed,
    FolderHold::Unreadable,
];

/// What holds a folder.
pub(super) fn held(why: FolderHold, count: Option<i64>) -> FolderHeld {
    FolderHeld {
        why,
        count,
        extra: Default::default(),
    }
}

/// What holds a folder, the gravest where several do: something running from it, then what would be lost with it, then its
/// being opened lately.
pub(super) fn hold_of(running: bool, lost: Option<FolderHeld>, opened: bool) -> Option<FolderHeld> {
    if running {
        return Some(held(FolderHold::Running, None));
    }
    lost.or_else(|| opened.then(|| held(FolderHold::Opened, None)))
}

/// Where git's folders of a checkout are, shared with every worktree of its repository.
async fn shared_by(git: &Git, checkout: &Path) -> Option<PathBuf> {
    let said = git.git(checkout, ["rev-parse", "--git-common-dir"]).await;
    let folder = checkout.join(said.ok()?);
    on_disk(move || real_path(&folder).ok()).await.flatten()
}

/// Whether git answers for the folder at `path` as its own, not for one above it.
async fn at_its_top(git: &Git, path: &Path) -> bool {
    let Ok(top) = git.top_level(path).await else {
        return false;
    };
    let (top, path) = (PathBuf::from(top), path.to_owned());
    let same =
        move || matches!((real_path(&top), real_path(&path)), (Ok(one), Ok(other)) if one == other);
    on_disk(same).await.unwrap_or(false)
}

/// Whether what is at `path` is a worktree of `repository`, at its top: what git says there is its own, and removing it as
/// one is git's to do.
pub(super) async fn is_worktree_of(git: &Git, repository: &Path, path: &Path) -> bool {
    let at = path.to_owned();
    // A worktree's `.git` is a file that says where its repository is; a repository's own is a folder. A link to a worktree
    // somewhere else isn't the folder that was made there.
    let linked = move || {
        let its = |path: &Path| std::fs::symlink_metadata(path);
        its(&at).is_ok_and(|found| found.is_dir())
            && its(&at.join(".git")).is_ok_and(|found| found.is_file())
    };
    if on_disk(linked).await != Some(true) || !at_its_top(git, path).await {
        return false;
    }
    let (its, the) = (shared_by(git, path).await, shared_by(git, repository).await);
    its.is_some() && its == the
}

/// Whether what is at a folder's place is what was made there.
async fn is_as_made(git: &Git, folder: &Folder) -> bool {
    if is_worktree_of(git, &folder.repository, &folder.path).await {
        return true;
    }
    let at = folder.path.clone();
    !folder.writes
        && on_disk(move || is_read_copy(&at)).await == Some(true)
        && at_its_top(git, &folder.path).await
}

/// The repositories of its submodules a worktree keeps for itself, which go with it.
fn own_modules(git_folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut left = vec![git_folder.join("modules")];
    while let Some(next) = left.pop() {
        let entries = match std::fs::read_dir(&next) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if next.join("HEAD").is_file() {
            // Its own submodules are kept inside it the same way.
            left.push(next.join("modules"));
            found.push(next);
            continue;
        }
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                left.push(entry.path());
            }
        }
    }
    Ok(found)
}

/// How many commits go with a folder that are nowhere else: a submodule's never pushed, whose repository a worktree keeps
/// for itself, and those made in a copy meant to be read. None where it can't be told.
async fn commits_lost(git: &Git, folder: &Folder) -> Option<i64> {
    if !folder.writes && is_read_copy(&folder.path) {
        let heads = ["rev-list", "--no-walk", "HEAD", "--branches"];
        let heads = git.git(&folder.path, heads).await.ok()?;
        let mut lost = 0;
        for head in heads.lines() {
            // Asked of the repository it was made from: what it doesn't have was made here.
            let known = format!("{head}^{{commit}}");
            let known = git.git(&folder.repository, ["cat-file", "-e", &known]);
            lost += i64::from(known.await.is_err());
        }
        return Some(lost);
    }
    let own = git.git(&folder.path, ["rev-parse", "--absolute-git-dir"]);
    let own = PathBuf::from(own.await.ok()?);
    let modules = on_disk(move || own_modules(&own)).await?.ok()?;
    let mut lost = 0;
    for module in modules {
        let count = ["rev-list", "--count", "--all", "HEAD", "--not", "--remotes"];
        lost += git.git(&module, count).await.ok()?.parse::<i64>().ok()?;
    }
    Some(lost)
}

/// What of a folder would be lost with it.
async fn lost_in(git: &Git, folder: &Folder, handed: &[Handed]) -> Option<FolderHeld> {
    let unreadable = Some(held(FolderHold::Unreadable, None));
    if !is_as_made(git, folder).await {
        return unreadable;
    }
    let Ok(changed) = git.uncommitted_files(&folder.path).await else {
        return unreadable;
    };
    let kept = |file: &&String| !handed_as(handed, &folder.path, file);
    let files = changed.iter().filter(kept).count();
    if files > 0 {
        let count = i64::try_from(files).unwrap_or(i64::MAX);
        return Some(held(FolderHold::Uncommitted, Some(count)));
    }
    match commits_lost(git, folder).await {
        None => unreadable,
        Some(0) => None,
        Some(commits) => Some(held(FolderHold::Unpushed, Some(commits))),
    }
}

/// What of what is in a task's folders would be lost with them, the gravest where several repositories differ: changes not
/// committed, or what git can't read, and what its agents wrote in its own folder, beside its worktrees. `handed` is the
/// pictures its lead showed that Althar keeps its own copy of, which aren't lost.
pub(super) async fn lost_with(
    git: &Git,
    candidate: &Candidate,
    handed: &[Handed],
) -> Option<FolderHeld> {
    let mut found = Vec::new();
    for folder in &candidate.folders {
        let at = folder.path.clone();
        if on_disk(move || there(&at)).await != Some(false) {
            found.extend(lost_in(git, folder, handed).await);
        }
    }
    for own in &candidate.task_folders {
        let own = own.clone();
        match on_disk(move || files_of_its_own(&own.path, &own.own)).await {
            Some(Some(0)) => {}
            Some(Some(files)) => found.push(held(FolderHold::Uncommitted, Some(files))),
            Some(None) | None => found.push(held(FolderHold::Unreadable, None)),
        }
    }
    let gravest = GRAVITY
        .into_iter()
        .find(|why| found.iter().any(|one| one.why == *why))?;
    let counts = found
        .iter()
        .filter(|one| one.why == gravest)
        .map(|one| one.count);
    Some(held(gravest, counts.sum()))
}

/// Whether a path is a folder with nothing in it; one that can't be read is taken to hold something.
fn is_empty(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

/// What removing a task's folders frees, their review copies too, measured together; none where it can't say. Its own folder
/// is measured whole, with what its agents wrote beside its worktrees.
pub(super) async fn size_of_all(candidate: &Candidate) -> Option<u64> {
    let whole = |folder: &Folder| {
        let around = folder.path.parent();
        let all = &candidate.task_folders;
        all.iter().any(|own| Some(own.path.as_path()) == around)
    };
    let mut paths: Vec<PathBuf> = candidate
        .task_folders
        .iter()
        .map(|own| own.path.clone())
        .collect();
    for folder in &candidate.folders {
        if !whole(folder) {
            paths.push(folder.path.clone());
        }
        let copy = folder.writes.then(|| review_copy_of(&folder.path));
        // What a removal that stopped half way left of them goes with them.
        let aside = (!whole(folder)).then(|| aside_of(&folder.path));
        paths.extend(copy.iter().map(|copy| aside_of(copy)).chain(aside));
        paths.extend(copy);
    }
    on_disk(move || {
        // An empty folder, as a task's own once its checkout was deleted by hand, frees nothing to speak of: not its block.
        paths.retain(|path| there(path) && !is_empty(path));
        owned_bytes(&paths).ok()
    })
    .await
    .flatten()
}
