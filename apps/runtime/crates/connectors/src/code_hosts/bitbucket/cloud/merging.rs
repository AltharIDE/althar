//! Merging on Bitbucket Cloud: in one of the ways a branch allows, at the head the person saw, or through the branch's merge
//! queue, which its merge puts a pull request in.

use serde_json::{Value, json};

use super::answers::{PullAnswer, Values, same_commit};
use super::{BitbucketCloud, failed};
use crate::code_hosts::bitbucket;
use crate::code_hosts::bitbucket::rules::{CloudKnown, CloudParticipants, cloud_rules_of};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    ChangeRequest, ChangeState, MergeHow, MergeMethod, MergeRules, MergeWays, QueueKind, Repository,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    /// How a branch may be merged into.
    #[derive(Default)]
    pub(super) struct Strategies {
        merge_strategies?: Vec<String>,
        // The one the repository's admins chose.
        default_merge_strategy?: Option<String>,
    }

    struct MergeQueue { uuid: String, state: String }

    /// A pull request in a queue, as it stands there: REMOVING once it is being taken out.
    struct Queued { status?: String }
}

impl Strategies {
    pub(super) fn allowed(&self) -> &[String] {
        self.merge_strategies.as_deref().unwrap_or_default()
    }

    pub(super) fn chosen(&self) -> Option<&str> {
        self.default_merge_strategy.as_ref()?.as_deref()
    }
}

/// Bitbucket's strategies, in the order Althar prefers them, and the way each merges.
const STRATEGIES: [(&str, MergeMethod); 6] = [
    ("squash", MergeMethod::Squash),
    ("squash_fast_forward", MergeMethod::Squash),
    ("merge_commit", MergeMethod::Merge),
    // Rebased, then a merge commit: still a merge commit on the target.
    ("rebase_merge", MergeMethod::Merge),
    ("rebase_fast_forward", MergeMethod::Rebase),
    ("fast_forward", MergeMethod::Rebase),
];

/// How a branch lets pull requests into it be merged: the way its repository chose first, then in the order Althar prefers.
pub fn merges_of(strategies: &[String], chosen: Option<&str>) -> Vec<MergeMethod> {
    bitbucket::merges_of(&STRATEGIES, strategies, chosen)
}

/// The strategy Althar merges with: the one the repository chose, or else the first Althar prefers that the branch allows.
pub fn strategy_of(strategies: &[String], chosen: Option<&str>) -> Option<String> {
    bitbucket::strategy_of(&STRATEGIES, strategies, None, chosen)
}

/// Whether a merge queue takes pull requests: ACTIVE and PAUSED (which holds landing) do; DRAINING and SUSPENDED refuse them,
/// INACTIVE needs none.
fn takes(queue: &MergeQueue) -> bool {
    !["INACTIVE", "DRAINING", "SUSPENDED"].contains(&queue.state.as_str())
}

impl BitbucketCloud {
    /// Branch restrictions only an admin may list: for anyone else, what they require stays unknown.
    pub(super) async fn merge_rules(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<MergeRules, ConnectorFailed> {
        let pull = self.pull(repository, change.number);
        let restrictions = format!(
            "{}/branch-restrictions?pagelen=100",
            self.repo(&repository.path)
        );
        let pull = self.http.cached::<CloudParticipants>(&pull);
        let restrictions = async { Ok(self.http.cached(&restrictions).await.ok()) };
        let (pull, restrictions) = tokio::try_join!(pull, restrictions)?;
        Ok(cloud_rules_of(&CloudKnown {
            target: &change.target,
            pull: &pull,
            restrictions: restrictions.as_ref(),
        }))
    }

    /// The merge queue taking pull requests on a branch, by its id: none where it has none, or the workspace hasn't the feature
    /// or won't say (as GitHub's).
    async fn queue_on(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<Option<String>, ConnectorFailed> {
        let at = format!(
            "{}/merge-queues?target_branch={}",
            self.repo(&repository.path),
            encode_component(branch)
        );
        match self.http.get::<Values<MergeQueue>>(&at).await {
            Ok(queues) => Ok(queues.0.into_iter().find(takes).map(|queue| queue.uuid)),
            Err(refused) if matches!(refused.reason, Reason::NotFound | Reason::Forbidden) => {
                Ok(None)
            }
            Err(refused) => Err(refused),
        }
    }

    /// Where a pull request is in a queue.
    fn queued_at(&self, repository: &Repository, queue: &str, number: Num) -> String {
        let (repo, queue) = (self.repo(&repository.path), encode_component(queue));
        format!("{repo}/merge-queues/{queue}/queue/{number}")
    }

    async fn in_queue(
        &self,
        repository: &Repository,
        queue: &str,
        number: Num,
    ) -> Result<bool, ConnectorFailed> {
        let at = self.queued_at(repository, queue, number);
        match self.http.get::<Queued>(&at).await {
            Ok(answer) => Ok(answer.status.as_deref() != Some("REMOVING")),
            Err(refused) if refused.reason == Reason::NotFound => Ok(false),
            Err(refused) => Err(refused),
        }
    }

    /// A change with whether it is in its target's queue.
    pub(super) async fn with_queue(
        &self,
        repository: &Repository,
        change: ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let queued = match self.queue_on(repository, &change.target).await? {
            None => false,
            Some(queue) => self.in_queue(repository, &queue, change.number).await?,
        };
        Ok(ChangeRequest {
            queued: Some(queued),
            ..change
        })
    }

    /// Bitbucket's merge, at the head Althar last saw: it takes no head, so the head is checked first. On a branch whose queue
    /// takes pull requests, it puts it in instead.
    async fn post_merge(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<(), ConnectorFailed> {
        let now = self.read(repository, change.number).await;
        let now = now.map_err(ConnectorFailed::nothing_done)?;
        // Bitbucket merges whatever the branch holds, so a push since is a 409, as GitHub's.
        if let (Some(seen), Some(head)) = (&change.head_sha, now.head())
            && !same_commit(head, seen)
        {
            let seen = althar_kit::js::slice_to(seen, 12);
            let message = format!("The pull request moved on to {head} since {seen} was seen");
            return Err(failed(Reason::Rejected, message).with_status(409));
        }
        let into = self.branch(&repository.path, &now.destination.branch.name);
        let branch: Result<Strategies, _> = self.http.cached(&into).await;
        let branch = branch.map_err(ConnectorFailed::nothing_done)?;
        let strategy =
            bitbucket::strategy_of(&STRATEGIES, branch.allowed(), how.method, branch.chosen());
        let body = strategy.map_or(json!({}), |one| json!({ "merge_strategy": one }));
        // Refused, Bitbucket says why: a merge check, a conflict, a draft. One that takes long answers 202 and lands later.
        let at = format!("{}/merge", self.pull(repository, change.number));
        self.http.json::<Value>("POST", &at, Some(&body)).await?;
        Ok(())
    }

    /// A pull request as it stands after something was done to it.
    async fn after(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await;
        let now: PullAnswer = now.map_err(ConnectorFailed::once_done)?;
        now.change(repository, None)
    }

    pub(super) async fn merge(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        if how.auto == Some(true) {
            return Err(failed(
                Reason::Rejected,
                "Bitbucket Cloud has no auto-merge",
            ));
        }
        self.post_merge(repository, change, how).await?;
        self.after(repository, change).await
    }

    /// Bitbucket Cloud has no auto-merge. Its merge queue is read and left through its API, and entered by its merge.
    pub(super) async fn merge_ways(
        &self,
        repository: &Repository,
        target: &str,
    ) -> Result<MergeWays, ConnectorFailed> {
        let queue = self.queue_on(repository, target).await?;
        Ok(MergeWays {
            queue: queue.map(|_| QueueKind::MergeQueue),
            auto_merge: false,
            server: None,
        })
    }

    /// Its merge, on a branch whose queue takes pull requests, puts it in instead (a 202); again, on one in it, changes nothing.
    pub(super) async fn enqueue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let Some(queue) = self.queue_on(repository, &change.target).await? else {
            let message = "The branch has no merge queue taking pull requests";
            return Err(failed(Reason::Rejected, message));
        };
        self.post_merge(repository, change, how).await?;
        let read = self.after(repository, change).await?;
        if read.state != ChangeState::Open {
            return Ok(read);
        }
        let queued = self.in_queue(repository, &queue, change.number).await;
        Ok(ChangeRequest {
            queued: Some(queued.map_err(ConnectorFailed::once_done)?),
            ..read
        })
    }

    /// Taken out as Bitbucket does it, a moment later: one in no queue is left as it is.
    pub(super) async fn leave_queue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        if let Some(queue) = self.queue_on(repository, &change.target).await?
            && self.in_queue(repository, &queue, change.number).await?
        {
            let at = self.queued_at(repository, &queue, change.number);
            self.http.json::<Value>("DELETE", &at, None).await?;
        }
        Ok(ChangeRequest {
            queued: Some(false),
            ..change.clone()
        })
    }
}
