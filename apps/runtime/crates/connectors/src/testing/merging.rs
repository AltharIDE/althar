//! Merging on the fake, as each host merges: plainly, with auto-merge, or through its queue or train.

use super::FakeService;
use super::state::{AskedMerge, MergedHow, State, number_of};
use crate::errors::{ConnectorFailed, Reason};
use crate::model::{
    ChangeRequest, ChangeState, LeftQueue, MergeHow, MergeMethod, MergeWays, Product, QueueKind,
    Repository,
};

impl FakeService {
    /// Whether the host merges a change by itself once asked to and its checks pass.
    pub(super) fn auto_merges(&self) -> bool {
        let own = matches!(self.product, Product::GitLab | Product::BitbucketDataCenter);
        self.options.auto_merge.unwrap_or(own)
    }

    /// Whether a merge on a branch with a queue puts a change in it, as GitHub's and Bitbucket Cloud's do.
    fn merges_by_queue(&self) -> bool {
        matches!(self.product, Product::GitHub | Product::BitbucketCloud)
    }

    /// A change is merged only at the head the caller read.
    fn at_head(&self, now: &ChangeRequest, read: &ChangeRequest) -> Result<(), ConnectorFailed> {
        if self.head_now(now) == read.head_sha {
            Ok(())
        } else {
            Err(self.refused_as(409, "Head branch was modified"))
        }
    }

    pub(super) async fn merge(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("merge").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        let now = self.here(&state, number)?;
        let auto = how.auto == Some(true);
        if let Some(method) = how.method
            && !repository.merges.contains(&method)
        {
            return Err(self.rejected(format!("Merging by {method} isn’t allowed here")));
        }
        if auto && !self.auto_merges() {
            return Err(self.rejected("This host has no auto-merge"));
        }
        // As GitHub: a draft, or a change already merged or closed, isn't merged; nor one whose head moved on.
        if now.draft {
            return Err(self.rejected("Pull request is in draft state"));
        }
        if now.state != ChangeState::Open {
            return Err(self.rejected("Pull request is not mergeable"));
        }
        self.at_head(&now, change)?;
        let method = how.method.or_else(|| repository.merges.first().copied());
        // GitHub turns auto-merge on only where its rules still wait on something: a change it would merge now, it merges.
        let waits = self.options.rules_wait.as_ref();
        let waits = waits.is_some_and(|waits| waits(number));
        let at_once = self.product == Product::GitHub && !waits;
        if auto && !at_once {
            state.asked_merge(change, MergedHow::Auto, method);
            state.about(number).auto_merging = true;
            return Ok(ChangeRequest {
                auto_merge: Some(true),
                ..now
            });
        }
        if !auto && state.queues && self.merges_by_queue() {
            state.asked_merge(change, MergedHow::Queue, None);
            state.queue(number);
            return Ok(ChangeRequest {
                queued: Some(true),
                ..now
            });
        }
        state.asked_merge(change, MergedHow::Merge, method);
        if !state.lands_later {
            state.land(number);
        }
        self.here(&state, number)
    }

    pub(super) async fn merge_without_queue(
        &self,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("mergeWithoutQueue").await?;
        let may = self.options.can_bypass_queue.as_ref();
        if !may.is_some_and(|may| may()) {
            return Err(self.failed(Reason::Forbidden, "Queue bypass is not allowed"));
        }
        let number = number_of(change.number);
        let mut state = self.lock();
        let now = self.here(&state, number)?;
        if now.draft || now.state != ChangeState::Open {
            return Err(self.rejected("Pull request is not mergeable"));
        }
        self.at_head(&now, change)?;
        state.asked_merge(change, MergedHow::Merge, None);
        state.land(number);
        Ok(ChangeRequest {
            queued: Some(false),
            ..self.here(&state, number)?
        })
    }

    pub(super) async fn merge_ways(
        &self,
        _repository: &Repository,
        _target: &str,
    ) -> Result<MergeWays, ConnectorFailed> {
        self.called("mergeWays").await?;
        let queue = match self.product {
            _ if !self.lock().queues => None,
            Product::GitHub | Product::BitbucketCloud => Some(QueueKind::MergeQueue),
            Product::GitLab => Some(QueueKind::MergeTrain),
            _ => None,
        };
        let server = match self.product {
            Product::GitLab => Some("GitLab 18.5 (the fake)"),
            Product::BitbucketDataCenter => Some("Bitbucket Data Center 9.4 (the fake)"),
            _ => None,
        };
        Ok(MergeWays {
            queue,
            auto_merge: self.auto_merges(),
            server: server.map(str::to_owned),
        })
    }

    pub(super) async fn enqueue(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
        _how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("enqueue").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        if !state.queues || self.product == Product::BitbucketDataCenter {
            return Err(self.rejected("There is no merge queue here"));
        }
        let now = self.here(&state, number)?;
        if now.state != ChangeState::Open || now.draft {
            return Err(self.rejected("It can’t be queued as it is"));
        }
        self.at_head(&now, change)?;
        state.asked_merge(change, MergedHow::Queue, None);
        state.queue(number);
        if self.product == Product::GitLab {
            state.about(number).auto_merging = true;
        }
        Ok(ChangeRequest {
            queued: Some(true),
            ..now
        })
    }

    pub(super) async fn leave_queue(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("leaveQueue").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        let about = state.about(number);
        if std::mem::take(&mut about.in_queue) {
            about.left_queue = Some(LeftQueue::Removed);
        }
        about.auto_merging = false;
        Ok(ChangeRequest {
            queued: Some(false),
            auto_merge: Some(false),
            ..self.here(&state, number)?
        })
    }
}

impl State {
    fn asked_merge(&mut self, change: &ChangeRequest, how: MergedHow, method: Option<MergeMethod>) {
        self.merges_asked.push(AskedMerge {
            number: number_of(change.number),
            how,
            method,
            head: change.head_sha.clone(),
        });
    }
}
