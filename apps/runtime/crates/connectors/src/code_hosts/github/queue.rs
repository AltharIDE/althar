//! Merging on GitHub: through a branch's merge queue, with its auto-merge, or plainly at the head the person saw; and where a
//! pull request stands in a queue, and the build it was judged on.

use serde_json::{Value, json};

use super::answers::PullAnswer;
use super::queue_state::QueuedPull;
use super::{GitHub, failed};
use crate::dates::iso;
use crate::errors::{ConnectorFailed, Reason};
use crate::json::fields;
use crate::model::{
    ChangeRequest, ChangeState, MergeHow, MergeMethod, MergeWays, Product, QueueKind, Repository,
};
use crate::shape::shape;

/// Puts a pull request in its merge queue, only at the head Althar last saw where it saw one.
const ENQUEUE: &str = "mutation($id: ID!, $head: GitObjectID) {
  enqueuePullRequest(input: { pullRequestId: $id, expectedHeadOid: $head }) { mergeQueueEntry { position } }
}";

/// Takes a pull request out of its merge queue before it merges.
const DEQUEUE: &str = "mutation($id: ID!) {
  dequeuePullRequest(input: { id: $id }) { mergeQueueEntry { id } }
}";

/// Whether a branch merges through a merge queue, which GraphQL alone says, and whether its repository allows auto-merge.
const BRANCH_QUEUE: &str = "query($owner: String!, $name: String!, $branch: String!) {
  repository(owner: $owner, name: $name) { autoMergeAllowed mergeQueue(branch: $branch) { id } }
}";

/// Where a pull request stands for merging, as GitHub sums it up, and whether its auto-merge is on.
const AUTO_MERGE_STATE: &str = "query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    autoMergeAllowed
    pullRequest(number: $number) { mergeStateStatus autoMergeRequest { enabledAt } }
  }
}";

/// Turns GitHub's auto-merge on, only at the head Althar read: it merges once the branch's rules are met.
const ENABLE_AUTO_MERGE: &str = "mutation($id: ID!, $head: GitObjectID, $method: PullRequestMergeMethod) {
  enablePullRequestAutoMerge(input: { pullRequestId: $id, expectedHeadOid: $head, mergeMethod: $method }) {
    pullRequest { autoMergeRequest { enabledAt } }
  }
}";

/// Turns it off before it merges.
const DISABLE_AUTO_MERGE: &str = "mutation($id: ID!) {
  disablePullRequestAutoMerge(input: { pullRequestId: $id }) { pullRequest { id } }
}";

/// Whether GitHub lets this account merge past a queue.
const AS_ADMIN: &str = "query($owner: String!, $name: String!, $number: Int!) {
            repository(owner: $owner, name: $name) { pullRequest(number: $number) { viewerCanMergeAsAdmin } }
          }";

shape! {
    struct Id { id: String }

    struct BranchQueue {
        auto_merge("autoMergeAllowed")?: bool,
        queue("mergeQueue"): Option<Id>,
    }

    struct BranchQueueAnswer { repository: Option<BranchQueue> }

    struct Standing {
        status("mergeStateStatus")?: String,
        request("autoMergeRequest")?: Option<Value>,
    }

    struct StandingIn {
        allowed("autoMergeAllowed")?: bool,
        pull("pullRequest"): Option<Standing>,
    }

    struct StandingAnswer { repository: Option<StandingIn> }

    /// What GitHub answers a merge.
    struct MergeAnswer {
        merged?: bool,
        sha?: Option<String>,
    }

    struct Admin { can("viewerCanMergeAsAdmin"): bool }
    struct AdminIn { pull("pullRequest"): Option<Admin> }
    struct AdminAnswer { repository: Option<AdminIn> }
}

althar_kit::js::patterns! {
    /// A server's refusal of a field it doesn't know.
    NO_SUCH_FIELD = any_case(r"doesn't exist|cannot query field");
}

impl GitHub {
    /// The variables a query names a pull request by.
    pub(super) fn named(repository: &Repository, change: &ChangeRequest) -> Value {
        let part = |at: usize| repository.path.get(at).map(|part| json!(part));
        fields([
            ("owner", part(0)),
            ("name", part(1)),
            ("number", Some(change.number.value())),
        ])
    }

    pub(super) fn no_pull(repository: &Repository, change: &ChangeRequest) -> ConnectorFailed {
        let message = format!(
            "No pull request #{} in {}",
            change.number,
            repository.path.join("/")
        );
        failed(Reason::NotFound, message)
    }

    /// Where a pull request stands for merging, as GitHub sums it up, its auto-merge, and whether the repository allows one.
    async fn standing(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<(Standing, bool), ConnectorFailed> {
        let named = Self::named(repository, change);
        let answer: StandingAnswer = self
            .http
            .graphql(&self.graphql, AUTO_MERGE_STATE, named)
            .await?;
        let allowed = answer.repository.as_ref().and_then(|one| one.allowed);
        let pull = answer.repository.and_then(|repository| repository.pull);
        let pull = pull.ok_or_else(|| Self::no_pull(repository, change))?;
        Ok((pull, allowed == Some(true)))
    }

    /// Runs a mutation whose answer says nothing Althar needs.
    pub(super) async fn mutate(
        &self,
        query: &str,
        variables: Value,
    ) -> Result<(), ConnectorFailed> {
        let _: Value = self.http.graphql(&self.graphql, query, variables).await?;
        Ok(())
    }

    /// A change just changed, as it was read: whether it conflicts is no longer known.
    fn changed(&self, change: &ChangeRequest) -> ChangeRequest {
        ChangeRequest {
            conflicts: None,
            updated_at: iso(self.http.now()).unwrap_or_default(),
            ..change.clone()
        }
    }

    /// The change in the queue, put there where it isn't yet: only at the head Althar read.
    async fn queued(
        &self,
        queue: &QueuedPull,
        change: &ChangeRequest,
    ) -> Result<(), ConnectorFailed> {
        if queue.inside {
            return Ok(());
        }
        let at = json!({ "id": change.id, "head": change.head_sha });
        self.mutate(ENQUEUE, at).await
    }

    /// GitHub's auto-merge, as `gh pr merge --auto` asks it (and T3 Code and Orca): one GitHub would merge now merges at once,
    /// at the head read; any other has auto-merge turned on at that head, and GitHub merges it once the branch's rules are
    /// met.
    async fn auto_merge(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        method: Option<MergeMethod>,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let standing = self.standing(repository, change).await;
        let (state, allowed) = standing.map_err(ConnectorFailed::nothing_done)?;
        // Asked only where `merge_ways` said it may: one turned off since is refused, never merged plainly instead.
        if !allowed {
            let message = format!("{} doesn’t allow auto-merge", repository.path.join("/"));
            return Err(failed(Reason::Rejected, message));
        }
        // Where GitHub would merge a pull request now, its hooks and its optional checks aside: it refuses auto-merge for
        // these.
        if matches!(
            state.status.as_deref(),
            Some("CLEAN" | "HAS_HOOKS" | "UNSTABLE")
        ) {
            return self.merge_plain(repository, change, method).await;
        }
        let method = match method.or(repository.merges.first().copied()) {
            Some(MergeMethod::Squash) => "SQUASH",
            Some(MergeMethod::Rebase) => "REBASE",
            Some(MergeMethod::Merge) | None => "MERGE",
        };
        let on = json!({ "id": change.id, "head": change.head_sha, "method": method });
        self.mutate(ENABLE_AUTO_MERGE, on).await?;
        Ok(ChangeRequest {
            state: ChangeState::Open,
            auto_merge: Some(true),
            ..self.changed(change)
        })
    }

    /// A direct merge, pinned to the head the person saw. GitHub remains the authority on every branch rule.
    async fn merge_plain(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        method: Option<MergeMethod>,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let method = method.or(repository.merges.first().copied());
        let body = fields([
            (
                "merge_method",
                Some(json!(method.unwrap_or(MergeMethod::Merge))),
            ),
            ("sha", change.head_sha.as_ref().map(|sha| json!(sha))),
        ]);
        let at = self.pull(repository, change.number);
        let answer: MergeAnswer = self
            .http
            .json("PUT", &format!("{at}/merge"), Some(&body))
            .await?;
        // Merged, as GitHub answers, it is: read back at once, it can still say open for a moment, and reading it takes as
        // long again.
        if answer.merged == Some(true) {
            return Ok(ChangeRequest {
                state: ChangeState::Merged,
                draft: false,
                queued: Some(false),
                ..self.changed(change)
            });
        }
        let read: Result<PullAnswer, _> = self.http.get(&at).await;
        Ok(read.map_err(ConnectorFailed::once_done)?.change())
    }

    /// Merges, as the model says.
    pub(super) async fn merge(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        // GitHub's own auto-merge, as Althar's line's merge where the repository allows it (ADR-081): GitHub has the last
        // word on its rules, the required checks it expects included, and merges with this computer asleep.
        if how.auto == Some(true) {
            return self.auto_merge(repository, change, how.method).await;
        }
        let in_queue = || ChangeRequest {
            state: ChangeState::Open,
            queued: Some(true),
            ..self.changed(change)
        };
        // A merge queue is the branch's normal way to merge, even where this account may bypass it. Ask before trying a
        // direct merge: an admin's successful merge would otherwise skip the queue. Never use a listening turn's cached no.
        let queue = match self.queue_of(repository, change).await {
            Ok(queue) => Some(queue),
            // Older Enterprise Servers have no merge-queue fields. Other lookup failures must not become a direct merge.
            Err(refused)
                if self.server
                    && refused.reason == Reason::Rejected
                    && refused.message.contains("isMergeQueueEnabled")
                    && NO_SUCH_FIELD.test(&refused.message) =>
            {
                None
            }
            Err(refused) => return Err(refused.nothing_done()),
        };
        if let Some(queue) = queue.filter(|queue| queue.enabled) {
            self.queued(&queue, change).await?;
            return Ok(in_queue());
        }
        match self.merge_plain(repository, change, how.method).await {
            // The queue may have been turned on since the read above. GitHub refuses a direct merge (405): ask again and put
            // it in the queue, which merges it once the queue's checks pass.
            Err(refused) if refused.status == Some(405) => {
                let queue = self.queue_of(repository, change).await;
                let Some(queue) = queue.ok().filter(|queue| queue.enabled) else {
                    return Err(refused);
                };
                self.queued(&queue, change).await?;
                Ok(in_queue())
            }
            merged => merged,
        }
    }

    /// Merges past the queue, as the model says.
    pub(super) async fn merge_without_queue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let named = Self::named(repository, change);
        let answer: Result<AdminAnswer, _> =
            self.http.graphql(&self.graphql, AS_ADMIN, named).await;
        let answer = answer.map_err(ConnectorFailed::nothing_done)?;
        let pull = answer.repository.and_then(|repository| repository.pull);
        if !pull.is_some_and(|pull| pull.can) {
            let message = "GitHub does not allow you to bypass this merge queue. Use the merge queue instead.";
            return Err(failed(Reason::Forbidden, message));
        }
        // No queue fallback: a refusal must not silently change the action the person chose.
        self.merge_plain(repository, change, None).await
    }

    /// How changes into a branch merge, as the model says.
    pub(super) async fn merge_ways(
        &self,
        repository: &Repository,
        target: &str,
    ) -> Result<MergeWays, ConnectorFailed> {
        let part = |at: usize| repository.path.get(at).map(|part| json!(part));
        let named = fields([
            ("owner", part(0)),
            ("name", part(1)),
            ("branch", Some(json!(target))),
        ]);
        let answer: Result<BranchQueueAnswer, _> =
            self.http.graphql(&self.graphql, BRANCH_QUEUE, named).await;
        let answer = match answer {
            Ok(answer) => answer.repository,
            // A GitHub Enterprise Server without merge queues refuses the question itself: it has none.
            Err(refused) if refused.reason == Reason::Rejected => None,
            Err(refused) => return Err(refused),
        };
        let enabled = answer.as_ref().is_some_and(|one| one.queue.is_some());
        self.heard_queue(repository, target, enabled);
        // A queue merges each in turn by itself; elsewhere GitHub's auto-merge is the line's merge where the repository
        // allows it.
        let allowed = answer.is_some_and(|one| one.auto_merge == Some(true));
        Ok(MergeWays {
            queue: enabled.then_some(QueueKind::MergeQueue),
            auto_merge: !enabled && allowed,
            server: None,
        })
    }

    /// Puts a change in the queue, only at the head Althar read: GitHub refuses to queue a head that moved since.
    pub(super) async fn enqueue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        _how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let queue = self.queue_of(repository, change).await;
        let queue = queue.map_err(ConnectorFailed::nothing_done)?;
        if !queue.enabled {
            let message = format!("{} has no merge queue", change.target);
            return Err(failed(Reason::Rejected, message));
        }
        self.queued(&queue, change).await?;
        Ok(ChangeRequest {
            state: ChangeState::Open,
            queued: Some(true),
            left_queue: Some(None),
            ..change.clone()
        })
    }

    /// Takes a change out of the queue, as the model says.
    pub(super) async fn leave_queue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let id = || json!({ "id": change.id });
        let left = self.queue_of(repository, change).await?.inside;
        if left {
            self.mutate(DEQUEUE, id()).await?;
        }
        // Auto-merge on, as Althar's line or anyone turned it on: off, so it doesn't merge.
        let off = async {
            let (state, _) = self.standing(repository, change).await?;
            if state.request.flatten().is_some() {
                self.mutate(DISABLE_AUTO_MERGE, id()).await?;
            }
            Ok::<_, ConnectorFailed>(())
        };
        // Out of the queue already, a refusal here isn't one of what was asked: where it stands now isn't known.
        off.await.map_err(|failed| match left {
            true => ConnectorFailed::new(
                Product::GitHub,
                Reason::InvalidResponse,
                format!(
                    "It left the merge queue, but whether its auto-merge is off couldn’t be read: {}",
                    failed.message
                ),
            ),
            false => failed,
        })?;
        Ok(ChangeRequest {
            queued: Some(false),
            auto_merge: Some(false),
            ..change.clone()
        })
    }
}
