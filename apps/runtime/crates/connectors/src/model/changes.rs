//! A change on a code host: a pull request, or GitLab's merge request; its checks, and what merging it needs.

use serde::{Deserialize, Serialize};

use super::kinds::{Person, words};
use super::repositories::MergeMethod;
use crate::json::{Num, said};

words! {
    /// Where a change stands. A declined Bitbucket pull request is closed.
    ChangeState {
        /// Open.
        Open = "open",
        /// Merged.
        Merged = "merged",
        /// Closed without merging.
        Closed = "closed",
    }

    /// Why a merge queue took a change out.
    LeftQueue {
        /// Its checks there failed.
        Checks = "checks",
        /// It conflicted.
        Conflict = "conflict",
        /// Someone took it out.
        Removed = "removed",
        /// It merged: a read can still say open for a moment after.
        Merged = "merged",
        /// Anything else.
        Other = "other",
    }

    /// Where a check stands.
    CheckState {
        /// Waiting to start.
        Queued = "queued",
        /// Under way.
        Running = "running",
        /// Done, and well.
        Passed = "passed",
        /// Done, and not.
        Failed = "failed",
        /// Not run.
        Skipped = "skipped",
        /// Stopped.
        Cancelled = "cancelled",
        /// Done, saying neither.
        Neutral = "neutral",
    }

    /// Which changes to list.
    ListedState {
        /// Open ones.
        Open = "open",
        /// Closed without merging.
        Closed = "closed",
        /// Merged.
        Merged = "merged",
        /// Every state.
        All = "all",
    }

    /// Where a change's reviews leave it, as the host sums them up.
    ReviewDecision {
        /// Approved.
        Approved = "approved",
        /// Changes asked for.
        ChangesRequested = "changes_requested",
        /// Still waiting on a review it needs.
        ReviewRequired = "review_required",
    }

    /// How a head's checks stand overall.
    ChecksOverall {
        /// All passed.
        Passed = "passed",
        /// One failed.
        Failed = "failed",
        /// One is under way.
        Running = "running",
    }

    /// Where one thing merging needs stands (DEV-204).
    NeedState {
        /// It is there.
        Met = "met",
        /// For someone to do something.
        Unmet = "unmet",
        /// On someone already asked, or something under way.
        Waiting = "waiting",
        /// The host doesn't say: never taken as met.
        Unknown = "unknown",
    }

    /// What a host requires of a change before it merges, beside its checks, a conflict and a draft, which a change says
    /// already.
    HostNeedKind {
        /// Approving reviews, `have` of `need` (absent where the host doesn't say how many), `who` approved, or, waiting,
        /// who is asked.
        Approvals = "approvals",
        /// A code owner's review, `who` it waits on.
        CodeOwners = "code_owners",
        /// None outstanding, else `who` asked for them.
        ChangesRequested = "changes_requested",
        /// Every conversation resolved, `have` of `need` resolved.
        Conversations = "conversations",
        /// Has what its target has, `have` commits behind where not.
        UpToDate = "up_to_date",
        /// Every commit signed, `have` not.
        Signatures = "signatures",
        /// Merged as squash or rebase, no merge commit.
        LinearHistory = "linear_history",
        /// Merges through its branch's queue, waiting once in it.
        MergeQueue = "merge_queue",
        /// Something else holds it back, in the host's words (`said`), or, without them, a rule Althar can't read.
        Other = "other",
    }

    /// A host's own line of changes to merge.
    QueueKind {
        /// GitHub's or Bitbucket Cloud's, on the branch.
        MergeQueue = "merge_queue",
        /// GitLab's, on the project.
        MergeTrain = "merge_train",
    }
}

/// A pull request, or GitLab's merge request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeRequest {
    /// The host's own id.
    pub id: String,
    /// Its number in its repository.
    pub number: Num,
    /// Its title.
    pub title: String,
    /// Its description, in Markdown.
    pub body: String,
    /// Its page.
    pub url: String,
    /// Where it stands.
    pub state: ChangeState,
    /// Whether it is a draft.
    pub draft: bool,
    /// The branch it comes from.
    pub source: String,
    /// The branch it goes into.
    pub target: String,
    /// The commit its branch is on.
    pub head_sha: Option<String>,
    /// The commit that landed this change, absent until the host can identify it.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub merge_commit: Option<Option<String>>,
    /// Who opened it.
    pub author: Option<Person>,
    /// Lines added.
    pub additions: Option<Num>,
    /// Lines taken away.
    pub deletions: Option<Num>,
    /// Files it touches.
    pub changed_files: Option<Num>,
    /// When it last changed.
    pub updated_at: String,
    /// Whether the host says it conflicts with its target branch. Absent where the host hasn't worked it out yet, or
    /// doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<bool>,
    /// The repository its branch is on, where that isn't the one it goes into: a fork's path, or none where the fork is
    /// gone. Null for a branch of the repository's own; absent where the host doesn't say, as a list may not.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub head_repository: Option<Option<Vec<String>>>,
    /// Whether the author lets maintainers of the target repository push to the source branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintainer_edits: Option<bool>,
    /// Whether it is in its target branch's merge queue: true as a merge put it there, and as the host says when asked
    /// (`change` with `queue`). Absent where it wasn't asked, or the host has no queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<bool>,
    /// Why the queue last took it out, as the host says when asked. Null where it never did.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub left_queue: Option<Option<LeftQueue>>,
    /// The merge-group commit whose checks the queue judged (not the pull request's head). Null where it can't be found, or
    /// it never was in a queue. Read with `queue`.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub queue_sha: Option<Option<String>>,
    /// Why the host couldn't identify the queue build, where that lookup failed.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub queue_error: Option<Option<String>>,
    /// Whether `queue_sha` is only the host's word for the build, unconfirmed. Whose its failures are isn't judged on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_unconfirmed: Option<bool>,
    /// Whether the host is set to merge it by itself once its checks pass (read with `queue`). Absent where the host
    /// doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_merge: Option<bool>,
}

/// One check on a change's head: a check run, a pipeline's job, a build status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// The host's own id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub state: CheckState,
    /// Its page.
    pub url: Option<String>,
    /// The workflow it is a job of.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Option<String>>,
    /// When it started.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub started_at: Option<Option<String>>,
    /// When it ended.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<Option<String>>,
    /// What the check said about itself, when it says.
    pub summary: Option<String>,
}

/// What a list of changes is narrowed to. Each filter left out narrows nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeQuery {
    /// Where they stand.
    pub state: ListedState,
    /// Its author's login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Words in its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Only those whose review is asked of the connected account (directly, or of a team it is in, where the host has
    /// teams).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_requested: Option<bool>,
    /// Only drafts, or only those ready for review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<bool>,
    /// Only those last updated at or before this time, to read on past the last of a listing that had more: where the host
    /// can (GitHub). A host that can't lists from the newest again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_until: Option<String>,
    /// How many at most, newest change first.
    pub limit: usize,
}

/// A change as a list gives it: what any change says, and, where the host says so in the same answer, where its reviews
/// leave it and how its head's checks stand overall. Null where the host doesn't say, or nothing applies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedChange {
    /// What any change says.
    #[serde(flatten)]
    pub change: ChangeRequest,
    /// The owner of the fork its branch is on, where it isn't the repository's own; null for the repository's own branch,
    /// or where the host doesn't say.
    pub fork_owner: Option<String>,
    /// Where its reviews leave it.
    pub review_decision: Option<ReviewDecision>,
    /// How its head's checks stand.
    pub checks: Option<ChecksOverall>,
    /// When it merged or closed; none while it is open, and where the host doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
}

/// A list of changes, newest change first, and whether the host has more than it holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeList {
    /// Each.
    pub changes: Vec<ListedChange>,
    /// Whether there are more.
    pub more: bool,
}

/// One thing a host requires of a change before it merges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostNeed {
    /// What it is.
    pub kind: HostNeedKind,
    /// Where it stands.
    pub state: NeedState,
    /// How many there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub have: Option<Num>,
    /// How many there must be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<Num>,
    /// Who it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<Vec<String>>,
    /// The host's own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

impl HostNeed {
    /// A need with nothing more to say of it.
    pub fn new(kind: HostNeedKind, state: NeedState) -> Self {
        Self {
            kind,
            state,
            have: None,
            need: None,
            who: None,
            said: None,
        }
    }
}

/// Which of a change's checks must pass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "RequiredSaid", into = "RequiredSaid")]
pub enum RequiredChecks {
    /// All of them.
    All,
    /// These, by name.
    Named(Vec<String>),
    /// The host can't tell.
    Unknown,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum RequiredSaid {
    Named(Vec<String>),
    Word(String),
    Nothing(()),
}

impl From<RequiredSaid> for RequiredChecks {
    fn from(said: RequiredSaid) -> Self {
        match said {
            RequiredSaid::Named(names) => Self::Named(names),
            RequiredSaid::Word(_) => Self::All,
            RequiredSaid::Nothing(()) => Self::Unknown,
        }
    }
}

impl From<RequiredChecks> for RequiredSaid {
    fn from(required: RequiredChecks) -> Self {
        match required {
            RequiredChecks::All => Self::Word("all".to_owned()),
            RequiredChecks::Named(names) => Self::Named(names),
            RequiredChecks::Unknown => Self::Nothing(()),
        }
    }
}

/// What merging a change needs, as its host says now (DEV-204): which of its checks must pass, and each of the rest, in
/// order, one the branch doesn't require left out. Read with `merge_rules`, where a host has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeRules {
    /// Which checks must pass.
    pub required_checks: RequiredChecks,
    /// Each of the rest.
    pub needs: Vec<HostNeed>,
    /// GitHub explicitly allows this viewer to bypass the queue; absent where unknown or there is no queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_bypass_queue: Option<bool>,
}

/// How changes into a branch merge on its host, as the host says now (ADR-081, "On every code host"): through the host's own
/// queue or merge train; with auto-merge, which merges one once its checks pass; or plainly, where Althar's own line stands
/// in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeWays {
    /// The host's queue; null where it has none.
    pub queue: Option<QueueKind>,
    /// The host merges a change itself once its checks pass, as Althar asks.
    pub auto_merge: bool,
    /// What the server said it is, where that decided the above: GitLab's version and tier, Data Center's version.
    pub server: Option<String>,
}

/// How Althar merges a change: in a way the repository allows, or with auto-merge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeHow {
    /// In which way; the first the repository allows where it isn't said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<MergeMethod>,
    /// Turn auto-merge on rather than merge now, where `merge_ways` says the host has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<bool>,
}

/// What `edit_change` sets on a change: its title, its description, the branch it goes into, or any of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeEdit {
    /// Its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Its description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The branch it goes into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

/// How bringing a change's branch up to date ended (ADR-081). Every ending but a failure is an answer, so the caller can say
/// it as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum BranchUpdate {
    /// The target branch is merged into it.
    Updated {
        /// The branch's commit now; null where the host does the merge in the background (GitHub's) and hasn't moved the
        /// branch yet.
        head: Option<String>,
    },
    /// It has everything the target has, so nothing was done.
    Current,
    /// The merge would conflict and nothing was done.
    Conflict {
        /// Those that conflict, as far as the host or Althar's copy could tell.
        files: Vec<String>,
    },
    /// The branch isn't at the head the caller read, because someone pushed meanwhile, so nothing was done.
    Moved {
        /// Where it is, where that could be read.
        head: Option<String>,
    },
    /// The account may not push to the branch, as one on an outside author's fork often isn't. Nothing was done.
    NoAccess {
        /// Why, in the host's words or Althar's.
        reason: String,
    },
}
