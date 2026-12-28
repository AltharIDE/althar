//! Where a pull request stands in its branch's merge queue, why it left it, and the merge-group build it was judged on.

use serde_json::json;

use super::answers::ParentsAnswer;
use super::{GitHub, Heard, lock};
use crate::errors::{ConnectorFailed, Reason};
use crate::model::{ChangeRequest, LeftQueue, Repository};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How long a branch found to have no merge queue is taken to have none: its pull requests aren't asked about one meanwhile,
/// so a repository without a queue costs one GraphQL call an hour per branch, and one that turns its queue on is heard
/// within the hour. One with a queue is asked each turn.
const NO_QUEUE_KEPT_MS: i64 = 60 * 60_000;

/// How many builds of removals are kept.
const BUILDS_KEPT: usize = 100;

/// Queue membership, the removal reason, and candidate commits. A removal's beforeCommit is not necessarily a merge-group
/// build.
const QUEUE: &str = "query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      isMergeQueueEnabled
      isInMergeQueue
      mergeQueueEntry { enqueuedAt headCommit { oid } }
      timelineItems(last: 1, itemTypes: [REMOVED_FROM_MERGE_QUEUE_EVENT]) { nodes { ... on RemovedFromMergeQueueEvent { reason createdAt beforeCommit { oid } } } }
    }
  }
}";

shape! {
    pub(super) struct Oid { oid?: Option<String> }

    pub(super) struct Entry {
        enqueued_at("enqueuedAt")?: String,
        head("headCommit")?: Option<Oid>,
    }

    pub(super) struct Removal {
        reason?: Option<String>,
        created_at("createdAt")?: String,
        before("beforeCommit")?: Option<Oid>,
    }

    pub(super) struct Timeline { nodes: Vec<Option<Removal>> }

    pub(super) struct QueuedPull {
        enabled("isMergeQueueEnabled"): bool,
        inside("isInMergeQueue"): bool,
        entry("mergeQueueEntry")?: Option<Entry>,
        timeline("timelineItems"): Timeline,
    }

    struct QueuedIn { pull("pullRequest"): Option<QueuedPull> }
    struct QueueAnswer { repository: Option<QueuedIn> }

    struct RunAnswer {
        head_sha: String,
        head_branch: Option<String>,
        event: String,
        created_at: String,
    }

    struct RunsAnswer { workflow_runs: Vec<RunAnswer> }
}

/// Why GitHub's merge queue took a pull request out, in Althar's words: its checks there failed, it conflicted, someone took
/// it out, or it merged.
pub fn left_queue_of(reason: Option<&str>) -> Option<LeftQueue> {
    match reason?.to_lowercase().as_str() {
        "" => None,
        "merged" => Some(LeftQueue::Merged),
        "failed_checks" => Some(LeftQueue::Checks),
        "merge_conflict" => Some(LeftQueue::Conflict),
        "manual" => Some(LeftQueue::Removed),
        _ => Some(LeftQueue::Other),
    }
}

impl QueuedPull {
    /// The last time the queue took it out.
    fn removed(&self) -> Option<&Removal> {
        self.timeline.nodes.last()?.as_ref()
    }

    fn left(&self) -> Option<LeftQueue> {
        left_queue_of(self.removed()?.reason.as_ref()?.as_deref())
    }
}

/// A queue's build of a pull request, as far as GitHub says.
struct Build {
    sha: Option<String>,
    /// GitHub couldn't be asked about this one: taken for now, and asked about again on the next read.
    provisional: bool,
    error: Option<String>,
}

impl Build {
    fn of(sha: Option<String>) -> Self {
        Self {
            sha,
            provisional: false,
            error: None,
        }
    }
}

/// The pull request a build is looked for, and what is known of it.
struct Sought<'a> {
    repository: &'a Repository,
    change: &'a ChangeRequest,
    candidate: Option<&'a str>,
    removed_at: Option<&'a str>,
    enqueued_at: Option<&'a str>,
}

impl Sought<'_> {
    /// Whether a run is of this pull request's place in the queue.
    fn ours(&self, run: &RunAnswer) -> bool {
        let branch = run.head_branch.as_deref().unwrap_or_default();
        let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        let ChangeRequest { target, number, .. } = self.change;
        let queue = format!("gh-readonly-queue/{target}/pr-{number}-");
        run.event == "merge_group" && branch.starts_with(&queue)
    }

    fn head(&self) -> Option<&str> {
        self.change.head_sha.as_deref()
    }
}

pub(super) fn queue_key(repository: &Repository, target: &str) -> String {
    format!("{} {target}", repository.path.join("/"))
}

impl GitHub {
    pub(super) fn heard_queue(&self, repository: &Repository, target: &str, said: bool) {
        let at = self.http.now();
        lock(&self.queues).insert(queue_key(repository, target), Heard { at, said });
    }

    /// Where a pull request stands with its target branch's merge queue, as GraphQL alone says: asked only where that
    /// matters.
    pub(super) async fn queue_of(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<QueuedPull, ConnectorFailed> {
        let named = Self::named(repository, change);
        let answer: QueueAnswer = self.http.graphql(&self.graphql, QUEUE, named).await?;
        let pull = answer.repository.and_then(|repository| repository.pull);
        let pull = pull.ok_or_else(|| Self::no_pull(repository, change))?;
        self.heard_queue(repository, &change.target, pull.enabled);
        Ok(pull)
    }

    /// An open change with where it stands in its branch's queue.
    pub(super) async fn with_queue(
        &self,
        repository: &Repository,
        change: ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        // Asked only where its branch has a queue, or may: one found without, a while ago, isn't asked again until it's due.
        let known = {
            let queues = lock(&self.queues);
            queues.get(&queue_key(repository, &change.target)).copied()
        };
        // Its branch known to have no queue, it is in none: out of one it was in, retargeted, or since the queue was turned
        // off.
        let outside = |change: ChangeRequest| ChangeRequest {
            queued: Some(false),
            left_queue: Some(None),
            ..change
        };
        let has = known.is_some_and(|known| known.said);
        if known.is_some_and(|known| {
            !known.said && known.within(self.http.now(), NO_QUEUE_KEPT_MS).is_some()
        }) {
            return Ok(outside(change));
        }
        let queue = match self.queue_of(repository, &change).await {
            Ok(queue) => queue,
            Err(refused) if has => return Err(refused),
            Err(refused) => {
                // Where GitHub refuses the question itself, as a GitHub Enterprise without queues does, it isn't asked again
                // for a while. Failing otherwise (unreachable, rate limited), the next turn asks again. Either way the read
                // stands without, saying nothing of a queue: listening isn't stopped by a question it didn't need.
                if matches!(refused.reason, Reason::Rejected | Reason::Forbidden) {
                    self.heard_queue(repository, &change.target, false);
                }
                return Ok(change);
            }
        };
        if !queue.enabled {
            return Ok(outside(change));
        }
        let build = self.build_of(repository, &change, &queue).await;
        Ok(ChangeRequest {
            queued: Some(queue.inside),
            left_queue: Some(queue.left()),
            queue_sha: Some(build.sha),
            queue_error: Some(build.error),
            queue_unconfirmed: build.provisional.then_some(true),
            ..change
        })
    }

    /// The merge-group commit the queue judged: while in the queue, its current entry's head; after it left, the removal's
    /// before commit.
    async fn build_of(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        queue: &QueuedPull,
    ) -> Build {
        let removed = queue.removed();
        let entry = queue.entry.iter().flatten().next();
        let commit = if queue.inside {
            entry.and_then(|entry| entry.head.as_ref()?.as_ref())
        } else {
            removed.and_then(|removed| removed.before.as_ref()?.as_ref())
        };
        let candidate = commit.and_then(|commit| commit.oid.as_ref()?.as_deref());
        let removed_at = removed.and_then(|removed| removed.created_at.as_deref());
        let key = format!(
            "{} {} {} {}",
            self.repo(&repository.path),
            change.number,
            removed_at.unwrap_or_default(),
            candidate.unwrap_or_default()
        );
        if !queue.inside {
            let builds = lock(&self.removed_builds);
            if let Some((_, known)) = builds.iter().find(|(one, _)| *one == key) {
                return Build::of(Some(known.clone()));
            }
        }
        // A candidate that is the pull request's own head isn't a queue build: fall back to the merge-group workflow runs,
        // else none.
        if queue.inside && candidate != change.head_sha.as_deref() {
            return Build::of(candidate.map(str::to_owned));
        }
        if !queue.inside && queue.left() != Some(LeftQueue::Checks) {
            return Build::of(None);
        }
        let sought = Sought {
            repository,
            change,
            candidate,
            removed_at: removed_at.filter(|_| !queue.inside),
            enqueued_at: entry
                .and_then(|entry| entry.enqueued_at.as_deref())
                .filter(|_| queue.inside),
        };
        let build = match self.merge_group_of(&sought).await {
            Ok((sha, provisional)) => Build {
                error: sha.is_none().then(|| {
                    "No matching merge-group build was found among the latest 100 merge-group workflow runs."
                        .to_owned()
                }),
                sha,
                provisional,
            },
            Err(why) => {
                let status = why.status.map(|status| format!(", {status}"));
                let (reason, status) = (json!(why.reason), status.unwrap_or_default());
                Build {
                    error: Some(format!(
                        "GitHub couldn't identify the merge-group build ({}{status}): {}",
                        reason.as_str().unwrap_or_default(),
                        why.message
                    )),
                    ..Build::of(None)
                }
            }
        };
        // Only a build GitHub confirmed is kept: one taken while it couldn't answer is asked about again on the next read.
        if let Some(sha) = build
            .sha
            .as_ref()
            .filter(|_| !queue.inside && !build.provisional)
        {
            let mut builds = lock(&self.removed_builds);
            builds.push((key, sha.clone()));
            if builds.len() > BUILDS_KEPT {
                builds.remove(0);
            }
        }
        build
    }

    async fn merge_group_runs(
        &self,
        repository: &Repository,
        query: &str,
    ) -> Result<Vec<RunAnswer>, ConnectorFailed> {
        let at = format!(
            "{}/actions/runs?event=merge_group&{query}exclude_pull_requests=true",
            self.repo(&repository.path)
        );
        let answer: RunsAnswer = self.http.get(&at).await?;
        Ok(answer.workflow_runs)
    }

    /// Validate a removal's candidate against merge-group workflow runs for this pull request's queue branch. Otherwise use
    /// the newest such build containing its head as a parent, no later than the removal. Never mistake its own checks for
    /// the queue build. Bounded to the latest 100 merge-group workflow runs; a missing build or refused lookup is reported
    /// explicitly by the caller. With the build, whether it is only GitHub's word.
    async fn merge_group_of(
        &self,
        sought: &Sought<'_>,
    ) -> Result<(Option<String>, bool), ConnectorFailed> {
        let (repository, head) = (sought.repository, sought.head());
        // The candidate first, by its own commit: a handful of runs. A busy repository's latest 100, each run's whole record,
        // can take GitHub longer than it is given to answer (#1327's did), and the candidate is the build as a rule. GitHub
        // out of reach or busy for that question alone, the candidate stands, provisionally: it is never kept as confirmed,
        // so the next read asks again. Answered without it, it is no build of this pull request's, and only the wider search
        // can name one.
        if let Some(candidate) = sought.candidate.filter(|one| Some(*one) != head) {
            let query = format!("head_sha={}&per_page=20&", encode_component(candidate));
            match self.merge_group_runs(repository, &query).await {
                Ok(runs) if runs.iter().any(|run| sought.ours(run)) => {
                    return Ok((Some(candidate.to_owned()), false));
                }
                Ok(_) => {}
                Err(why) if matches!(why.reason, Reason::Unreachable | Reason::RateLimited) => {
                    return Ok((Some(candidate.to_owned()), true));
                }
                Err(why) => return Err(why),
            }
        }
        let until = sought.removed_at.map(|at| format!("<={at}"));
        let within = until.or_else(|| Some(format!(">={}", sought.enqueued_at?)));
        let within = within.map(|within| format!("created={}&", encode_component(&within)));
        let query = format!("per_page=100&{}", within.unwrap_or_default());
        let runs = self.merge_group_runs(repository, &query).await?;
        let fits = |run: &RunAnswer| {
            sought.ours(run)
                && sought
                    .removed_at
                    .is_none_or(|at| run.created_at.as_str() <= at)
                && sought
                    .enqueued_at
                    .is_none_or(|at| run.created_at.as_str() >= at)
                && Some(run.head_sha.as_str()) != head
        };
        let mut matching: Vec<&RunAnswer> = runs.iter().filter(|run| fits(run)).collect();
        let candidate = sought.candidate;
        if let Some(candidate) = candidate
            && matching.iter().any(|run| run.head_sha == candidate)
        {
            return Ok((Some(candidate.to_owned()), false));
        }
        matching.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        let mut seen: Vec<&str> = Vec::new();
        for run in matching {
            if seen.contains(&run.head_sha.as_str()) {
                continue;
            }
            seen.push(&run.head_sha);
            let made = self.parents_of(repository, &run.head_sha).await?;
            let own = |parent: &String| {
                Some(parent.as_str()) == head || Some(parent.as_str()) == candidate
            };
            if made.iter().any(own) {
                return Ok((Some(run.head_sha.clone()), false));
            }
        }
        Ok((None, false))
    }

    /// A commit's parents, in order.
    pub(super) async fn parents_of(
        &self,
        repository: &Repository,
        sha: &str,
    ) -> Result<Vec<String>, ConnectorFailed> {
        let at = format!(
            "{}/commits/{}",
            self.repo(&repository.path),
            encode_component(sha)
        );
        let answer: ParentsAnswer = self.http.get(&at).await?;
        Ok(answer.parents.into_iter().map(|one| one.sha).collect())
    }
}
