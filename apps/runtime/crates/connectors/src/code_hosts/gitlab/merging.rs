//! Merging on GitLab: onto a merge train, once its pipeline passes, or plainly at the head the person saw; and where a merge
//! request stands on its train.

use serde_json::{Value, json};

use super::answers::{MergeAnswer, Pipeline, ProjectAnswer};
use super::rules::{
    ApprovalStateAnswer, ApprovalsAnswer, GitLabKnown, ProjectRules, RequestRules, ReviewerAnswer,
    gitlab_rules_of,
};
use super::{GitLab, failed};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields};
use crate::model::{
    ChangeRequest, LeftQueue, MergeHow, MergeMethod, MergeRules, MergeWays, QueueKind, Repository,
};
use crate::shape::shape;

shape! {
    struct TrainPipeline {
        sha?: Option<String>,
        status?: Option<String>,
    }

    /// Where a merge request stands on its merge train: `idle`, `fresh` or `stale` while active; `merging`, `merged` or
    /// `skip_merged` once complete.
    struct TrainAnswer {
        status: String,
        pipeline?: Option<TrainPipeline>,
    }

    struct VersionAnswer { version: String }
}

/// What GitLab says stops a merge, in its own words, from its documentation of `detailed_merge_status`.
fn not_mergeable(status: &str) -> Option<&'static str> {
    Some(match status {
        "ci_must_pass" => "A CI/CD pipeline must succeed before merge.",
        "ci_still_running" => "A CI/CD pipeline is still running.",
        "conflict" => "Conflicts exist between the source and target branches.",
        "discussions_not_resolved" => "All discussions must be resolved before merge.",
        "draft_status" => "Can’t merge because the merge request is a draft.",
        "merge_request_blocked" => "Blocked by another merge request.",
        "need_rebase" => {
            "The merge request must be rebased. Rebase it on GitLab, then accept it again."
        }
        "not_approved" => "Approval is required before merge.",
        "not_open" => "The merge request must be open before merge.",
        "requested_changes" => "The merge request has reviewers who have requested changes.",
        _ => return None,
    })
}

/// Whether a merge squashes: as the person asks, or else as the project does first.
fn squashes(repository: &Repository, how: MergeHow) -> bool {
    let own = repository.merges.first().copied();
    how.method.or(own) == Some(MergeMethod::Squash)
}

/// Where a merge request stands on its merge train.
enum Train {
    /// On it, or done with it, as GitLab says.
    On(TrainAnswer),
    /// Taken off it: the pipeline it last ran there.
    Was(TrainPipeline),
    /// Never on one.
    Never,
}

impl GitLab {
    /// Where a merge request stands on its merge train. One that isn't on it (404) may have been taken off, and its entry gone
    /// with it: its train pipelines of before then say. Refusals remain unknown, never a false departure.
    async fn train_of(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<Train, ConnectorFailed> {
        let project = self.project(repository);
        let at = format!("{project}/merge_trains/merge_requests/{number}");
        match self.http.get::<TrainAnswer>(&at).await {
            Ok(train) => return Ok(Train::On(train)),
            Err(refused) if refused.reason != Reason::NotFound => return Err(refused),
            Err(_) => {}
        }
        let at = format!("{project}/merge_requests/{number}/pipelines?per_page=100");
        let pipelines: Vec<Pipeline> = self.http.get(&at).await?;
        let train = format!("refs/merge-requests/{number}/train");
        let ours = pipelines
            .into_iter()
            .filter(|one| one.reference.as_ref() == Some(&train));
        let newest = ours.reduce(|newest, one| if one.id > newest.id { one } else { newest });
        Ok(newest.map_or(Train::Never, |pipeline| {
            Train::Was(TrainPipeline {
                sha: pipeline.sha.map(Some),
                status: pipeline.status.map(Some),
            })
        }))
    }

    /// A merge request with where it stands on its merge train, or why GitLab wouldn't say.
    pub(super) async fn on_train(
        &self,
        repository: &Repository,
        number: Num,
        change: ChangeRequest,
    ) -> ChangeRequest {
        let unsaid = |error: String, change: ChangeRequest| ChangeRequest {
            queue_error: Some(Some(error)),
            ..change
        };
        let (status, pipeline) = match self.train_of(repository, number).await {
            Err(refused) => {
                let reason = json!(refused.reason);
                let status = refused.status.map(|status| format!(", {status}"));
                let error = format!(
                    "GitLab couldn't read the merge train ({}{}): {}",
                    reason.as_str().unwrap_or_default(),
                    status.unwrap_or_default(),
                    refused.message
                );
                return unsaid(error, change);
            }
            Ok(Train::Never) => {
                return ChangeRequest {
                    queued: Some(false),
                    left_queue: Some(None),
                    queue_sha: Some(None),
                    ..change
                };
            }
            Ok(Train::Was(pipeline)) => (None, Some(pipeline)),
            Ok(Train::On(train)) => (Some(train.status), train.pipeline.flatten()),
        };
        let (queued, merged) = match status.as_deref() {
            None => (false, false),
            Some("idle" | "fresh" | "stale" | "merging") => (true, false),
            Some("merged" | "skip_merged") => (false, true),
            Some(status) => {
                let error = format!("GitLab reported an unknown merge-train status: {status}");
                return unsaid(error, change);
            }
        };
        let TrainPipeline { sha, status } = pipeline.unwrap_or(TrainPipeline {
            sha: None,
            status: None,
        });
        let left = if merged {
            Some(LeftQueue::Merged)
        } else {
            let failed = status.flatten().as_deref() == Some("failed");
            failed.then_some(LeftQueue::Checks)
        };
        ChangeRequest {
            queued: Some(queued),
            left_queue: Some(left),
            // The merge train's pipeline ran on its merge commit: its jobs are read by its SHA.
            queue_sha: Some(sha.flatten()),
            ..change
        }
    }

    pub(super) async fn merge(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        // Auto-merge: `auto_merge` on newer servers, "merge when pipeline succeeds" on older ones, which newer ones still
        // take.
        let auto = (how.auto == Some(true)).then(|| json!(true));
        let body = fields([
            ("squash", Some(json!(squashes(repository, how)))),
            // Only the head Althar last saw: a push since then isn't merged unseen, and GitLab says 409.
            ("sha", change.head_sha.as_ref().map(|sha| json!(sha))),
            ("auto_merge", auto.clone()),
            ("merge_when_pipeline_succeeds", auto),
        ]);
        let at = format!("{}/merge", self.request(repository, change.number));
        let merged = self.http.json::<MergeAnswer>("PUT", &at, Some(&body)).await;
        match merged {
            // 405 says only that it can't merge; the merge request says why.
            Err(refused) if refused.status == Some(405) => {
                let now = self.read(repository, change.number).await;
                let now = now.map_err(ConnectorFailed::nothing_done)?;
                let why = now.detailed_merge_status.as_deref().and_then(not_mergeable);
                let message = why.map_or(refused.message, str::to_owned);
                Err(failed(Reason::Rejected, message).with_status(405))
            }
            merged => Ok(self.may_not(merged).await?.change()),
        }
    }

    /// Each by ETag where GitLab gives one; approval rules are Premium's, and a reviewer's state may not be said: without
    /// them, what they'd say isn't.
    pub(super) async fn merge_rules(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<MergeRules, ConnectorFailed> {
        let project = self.project(repository);
        let at = self.request(repository, change.number);
        let itself = format!("{at}?include_diverged_commits_count=true");
        let approvals = format!("{at}/approvals");
        let state = format!("{at}/approval_state");
        let reviewers = format!("{at}/reviewers");
        let (project, request, approvals, state, reviewers) = tokio::try_join!(
            self.http.cached::<ProjectRules>(&project),
            self.http.cached::<RequestRules>(&itself),
            async { Ok(self.http.cached::<ApprovalsAnswer>(&approvals).await.ok()) },
            async { Ok(self.http.cached::<ApprovalStateAnswer>(&state).await.ok()) },
            async {
                Ok(self
                    .http
                    .cached::<Vec<ReviewerAnswer>>(&reviewers)
                    .await
                    .ok())
            },
        )?;
        Ok(gitlab_rules_of(&GitLabKnown {
            project,
            request,
            approvals,
            state,
            reviewers,
        }))
    }

    /// Read each time, as the project's settings and the server's version can change: a merge is rare, and two reads are
    /// cheap.
    pub(super) async fn merge_ways(
        &self,
        repository: &Repository,
        _target: &str,
    ) -> Result<MergeWays, ConnectorFailed> {
        let settings: ProjectAnswer = self.http.cached(&self.project(repository)).await?;
        let version = format!("{}/version", self.api);
        let version = self.http.cached::<VersionAnswer>(&version).await.ok();
        let trains = settings.merge_trains_enabled.flatten() == Some(true);
        Ok(MergeWays {
            queue: trains.then_some(QueueKind::MergeTrain),
            // Every tier merges once a pipeline passes, as long as GitLab has had pipelines.
            auto_merge: true,
            server: version.map(|said| format!("GitLab {}", said.version)),
        })
    }

    /// A merge train takes it at its head, and merges it once the train's pipeline for it passes.
    pub(super) async fn enqueue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let body = fields([
            ("sha", change.head_sha.as_ref().map(|sha| json!(sha))),
            ("squash", Some(json!(squashes(repository, how)))),
            ("auto_merge", Some(json!(true))),
            ("when_pipeline_succeeds", Some(json!(true))),
        ]);
        let at = format!(
            "{}/merge_trains/merge_requests/{}",
            self.project(repository),
            change.number
        );
        let taken = self.http.json::<Value>("POST", &at, Some(&body)).await;
        self.may_not(taken).await?;
        let now = self.read(repository, change.number).await;
        let now = now.map_err(ConnectorFailed::once_done)?;
        Ok(ChangeRequest {
            queued: Some(true),
            ..now.change()
        })
    }

    /// Cancelling auto-merge takes it off its merge train too.
    pub(super) async fn leave_queue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let now = self.read(repository, change.number).await?;
        if !now.is_open() || now.merge_when_pipeline_succeeds.flatten() != Some(true) {
            return Ok(now.change());
        }
        let at = self.request(repository, change.number);
        let at = format!("{at}/cancel_merge_when_pipeline_succeeds");
        let left = self.http.json::<MergeAnswer>("POST", &at, None).await;
        Ok(self.may_not(left).await?.change())
    }
}
