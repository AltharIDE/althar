//! Bringing a branch up to date in a copy of Althar's own (ADR-081): the hosts that have no call for it (GitLab's only
//! rebases, Bitbucket has none) get the target branch merged into the change's branch in a throwaway clone made for it, and
//! pushed plainly. Never a rebase and never forced: a branch that moved since is left alone and said so, and a conflict is
//! only read, never settled.

use futures_util::future::BoxFuture;

use crate::model::PushTarget;

/// One branch to fetch from a repository, as a push is signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchAt {
    /// The repository.
    pub target: PushTarget,
    /// The branch.
    pub branch: String,
}

/// What to merge, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyMerge {
    /// The change's branch, which is brought up to date: its own repository's, or a fork's.
    pub into: BranchAt,
    /// The commit it was read at.
    pub head: String,
    /// The branch it goes into, in the repository the change is on, which is merged in.
    pub from: BranchAt,
    /// Whether to push the merge. Without, only to find whether it conflicts, and in which files.
    pub push: bool,
}

/// How a merge in a copy ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyMerged {
    /// Merged: the commit it made.
    Updated(String),
    /// It has everything already.
    Current,
    /// It conflicts, in these files.
    Conflict(Vec<String>),
    /// The branch is not where it was read: another push got there first. Its head now, where it could be read.
    Moved(Option<String>),
    /// Git could not read or write the branch, or the host refused the push: its words.
    Refused(String),
}

/// Merges one branch into another in a copy: git's own, or a test's stand-in.
pub trait MergeInCopy: Send + Sync {
    /// Merges, and says how it ended. The copy is gone after, however that was.
    fn merge(&self, merge: CopyMerge) -> BoxFuture<'_, CopyMerged>;
}
