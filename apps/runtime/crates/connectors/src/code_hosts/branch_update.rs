//! `update_branch` on the hosts that have no call for it (GitLab, Bitbucket Cloud and Data Center): stop where the change can't
//! or shouldn't be updated, then merge the target into the branch in a copy and push it plainly (`branch_copy`). What differs
//! between those hosts is how they read a change and sign git in; the rest is here, so they end alike.

use super::branch_copy::{BranchAt, CopyMerge, CopyMerged, MergeInCopy};
use crate::errors::{ConnectorFailed, Reason};
use crate::model::{
    Asked, BranchUpdate, ChangeRequest, ChangeState, ChangeWords, Product, PushTarget, Repository,
    not_open,
};

/// Why a fork's branch can't be updated, said for the person to pass on.
const GONE: &str = "The fork the branch is on is gone or Althar’s account can’t see it, so there is no branch to push to.";

/// A host whose branches are updated in a copy.
pub(super) trait UpdatedInCopy: Sync {
    /// Its words for a change.
    fn called(&self) -> (Product, ChangeWords);

    /// A repository the change's branch is on, where it isn't the one it goes into: none where the host won't show it.
    fn fork_at<'a>(
        &'a self,
        into: &'a Repository,
        path: &'a [String],
    ) -> Asked<'a, Option<Repository>>;

    /// Where git pushes to a repository, signed in.
    fn pushes_to<'a>(&'a self, repository: &'a Repository) -> Asked<'a, PushTarget>;
}

/// Brings a change's branch up to date, from the change as the host has it now.
pub(super) async fn update_in_copy(
    host: &impl UpdatedInCopy,
    merge: &dyn MergeInCopy,
    repository: &Repository,
    now: ChangeRequest,
    expected_head: &str,
) -> Result<BranchUpdate, ConnectorFailed> {
    let (product, words) = host.called();
    if now.state != ChangeState::Open {
        return Err(not_open(product, words, now.number, now.state));
    }
    // Another push since the caller read it: never merged unseen, and never overwritten.
    if now.head_sha.as_deref() != Some(expected_head) {
        return Ok(BranchUpdate::Moved { head: now.head_sha });
    }
    let on = now.head_repository.flatten();
    let own = on.is_none();
    let fork = match on {
        None => Some(repository.clone()),
        Some(path) if path.is_empty() => None,
        Some(path) => host.fork_at(repository, &path).await?,
    };
    let Some(fork) = fork else {
        return Ok(BranchUpdate::NoAccess {
            reason: GONE.to_owned(),
        });
    };
    let into = BranchAt {
        target: host.pushes_to(&fork).await?,
        branch: now.source,
    };
    let from = BranchAt {
        target: host.pushes_to(repository).await?,
        branch: now.target,
    };
    let merged = merge.merge(CopyMerge {
        into,
        head: expected_head.to_owned(),
        from,
        push: true,
    });
    match merged.await {
        CopyMerged::Updated(head) => Ok(BranchUpdate::Updated { head: Some(head) }),
        CopyMerged::Current => Ok(BranchUpdate::Current),
        CopyMerged::Conflict(files) => Ok(BranchUpdate::Conflict { files }),
        CopyMerged::Moved(head) => Ok(BranchUpdate::Moved { head }),
        // A fork the account may not push to is the usual reason; the host's own words say which.
        CopyMerged::Refused(message) if own => {
            Err(ConnectorFailed::new(product, Reason::Rejected, message))
        }
        CopyMerged::Refused(reason) => Ok(BranchUpdate::NoAccess { reason }),
    }
}
