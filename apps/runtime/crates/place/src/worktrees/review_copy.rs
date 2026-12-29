//! What a review reads (packages/runtime/src/workspace/worktrees/reviewCopy.ts; docs/architecture/04, 05): a throwaway
//! copy of the lead's worktree as it stood when the round began, not the worktree itself. A reviewer only reads, but
//! whatever gets past the rules and the agent's sandbox lands in the copy rather than in the lead's work; and the copy
//! doesn't move if the person talks to the lead during the review. Each round commits the worktree's tree (untracked files
//! included) as a snapshot the record keeps, and the copy checks it out. Althar's own folder, `.althar/`, is as the head
//! has it: what the lead keeps there is never reviewed work, so a commit of the work holds what the review read.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use althar_git::{Git, GitFailed};

/// The node key of the thread a review after a merge runs in.
pub const MERGE_REVIEW: &str = "merge_review";

/// A folder of the task's reviews: `<project>/.review/<name of the task's folder, and more>/<repository>`.
fn beside(worktree: &Path, more: &str) -> PathBuf {
    let name = |path: &Path| path.file_name().map(OsStr::to_owned).unwrap_or_default();
    let parent = |path: &Path| path.parent().unwrap_or(path).to_owned();
    let task = parent(worktree);
    let mut own: OsString = name(&task);
    own.push(more);
    parent(&task).join(".review").join(own).join(name(worktree))
}

/// Where a task's reviews read: `<project>/.review/<task>/<repository>`, beside the task's folder rather than in it, so a
/// lead that starts in its task's folder, as one of several repositories does, never finds them there.
pub fn review_copy_of(worktree: &Path) -> PathBuf {
    beside(worktree, "")
}

/// Where a review after a merge reads, beside the task's other review copies: `<project>/.review/<task>-after-<n>/
/// <repository>`, the merged head checked out.
pub fn merge_copy_of(worktree: &Path, number: Option<i64>) -> PathBuf {
    let after = number.map_or_else(|| "merge".to_owned(), |number| number.to_string());
    beside(worktree, &format!("-after-{after}"))
}

/// Where a task's reviewer reads the lead's evidence, beside the copies it reads: from one of the copies.
pub fn evidence_folder_of(copy: &Path) -> PathBuf {
    copy.parent().unwrap_or(copy).join(".evidence")
}

/// A round's snapshot, and the copy that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub copy: PathBuf,
    pub commit: String,
    pub tree: String,
}

/// Snapshots the worktree as it stands and makes the review copy hold it: the snapshot's commit and tree. What is written
/// in the copy is thrown away, which is what it is for: it is only ever at the path made of the worktree's here.
pub async fn snapshot_for_review(
    git: &Git,
    worktree: &Path,
    round: i64,
) -> Result<Snapshot, GitFailed> {
    let tree = git.work_tree_of(worktree).await?;
    let head = git.git(worktree, ["rev-parse", "HEAD"]).await?;
    let message = format!("What review round {} reads", round + 1);
    let commit = git.commit_tree(worktree, &tree, &[&head], &message).await?;
    let copy = review_copy_of(worktree);
    if copy.exists() {
        let args = ["checkout", "--detach", "--force", &commit];
        git.git(&copy, args).await?;
        git.git(&copy, ["clean", "-fdq"]).await?;
    } else {
        let at = copy.to_string_lossy();
        let args = ["worktree", "add", "--detach", &at, &commit];
        git.git(worktree, args).await?;
    }
    Ok(Snapshot { copy, commit, tree })
}
