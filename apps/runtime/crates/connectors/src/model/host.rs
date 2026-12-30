//! What a code host offers Althar (docs/architecture/06); its releases are `HostReleases`'s (ADR-081).

use serde::{Deserialize, Serialize};

use super::Asked;
use super::changes::{
    BranchUpdate, ChangeEdit, ChangeList, ChangeQuery, ChangeRequest, Check, ListedChange,
    MergeHow, MergeRules, MergeWays,
};
use super::hosting::{ChangeWords, HostCapabilities, Hosting, PictureUpload};
use super::kinds::{Account, Person, Product};
use super::repositories::{
    ListedRepository, NewHostRepository, PushTarget, Repository, RepositoryOwner, RepositoryReach,
};
use super::reviews::{Activity, ChangeToReview, Comment, NewReview, PostedReview, Reply};
use crate::code_hosts::releases::HostReleases;
use crate::http::Allowance;
use crate::json::Num;

/// A change to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewChange {
    /// Its title.
    pub title: String,
    /// Its description, in Markdown.
    pub body: String,
    /// The branch it comes from.
    pub source: String,
    /// The branch it goes into.
    pub target: String,
    /// Whether it opens as a draft.
    pub draft: bool,
    /// The fork the branch is on, for a change into the repository it was forked from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Repository>,
}

/// One of a check's messages on a line of a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    /// The file.
    pub path: String,
    /// The line.
    pub line: Num,
    /// What it says.
    pub message: String,
    /// A test runner's failure has its test here (Vitest's "file > test").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `failure`, `warning` and the like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
}

/// One of a job's steps, by its name, with how it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// "Run actions/checkout@v5", "Run echo …".
    pub name: String,
    /// Success, failure, skipped.
    pub conclusion: Option<String>,
}

/// The workflow file a job ran from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowFile {
    /// Its path.
    pub path: String,
    /// What it says, at the commit the job ran on.
    pub text: String,
}

/// A file a check kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Artifact {
    /// The host's own id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// How big it is, in bytes.
    pub size: Num,
}

/// What a code host offers Althar. What only some have answers none where a host hasn't it.
pub trait CodeHost: HostReleases {
    /// The product it is.
    fn product(&self) -> Product;

    /// What it calls a change.
    fn words(&self) -> ChangeWords;

    /// What it can do.
    fn capabilities(&self) -> HostCapabilities;

    /// What its product does its own way, the same on every connection to it.
    fn hosting(&self) -> &'static Hosting;

    /// Who the connection signs in as.
    fn account(&self) -> Asked<'_, Account>;

    /// A repository by its path.
    fn repository<'a>(&'a self, path: &'a [String]) -> Asked<'a, Repository>;

    /// The open change from a branch, if there is one: how a change opened some other way is adopted. `from` is the fork the
    /// branch is on, for a change into the repository it was forked from; without it, the branch is the repository's own.
    fn find_change<'a>(
        &'a self,
        repository: &'a Repository,
        source: &'a str,
        from: Option<&'a Repository>,
    ) -> Asked<'a, Option<ChangeRequest>>;

    /// Every open change from a branch, as `find_change` finds the first: one into each of the repository's branches it goes
    /// to. Where a fork's branch went to the repository it came from, one is the change it went there as, and several leave
    /// it unsaid which.
    fn find_changes<'a>(
        &'a self,
        repository: &'a Repository,
        source: &'a str,
        from: Option<&'a Repository>,
    ) -> Asked<'a, Vec<ChangeRequest>>;

    /// Opens a change; one already open from the branch is returned instead of a second.
    fn open_change<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a NewChange,
    ) -> Asked<'a, ChangeRequest>;

    /// A change as the host has it now. With `queue`, whether an open one is in its target branch's merge queue too, why the
    /// queue last took it out, and the merge-group commit it judged, however it got there: asked only where that branch has
    /// a queue, as the host learns once a while per branch, so one without costs nothing more. Absent where the branch has
    /// none, or the host couldn't say.
    fn change<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
        queue: bool,
    ) -> Asked<'a, ChangeRequest>;

    /// The repository's changes, whoever opened them, newest change first, narrowed as the query says, to its limit; and
    /// whether there are more. Read-only. Refused as `forbidden`, with the `scope` it needs, where the connection lacks one;
    /// as `rejected` (`no_listing`) where the host can't.
    fn list_changes<'a>(
        &'a self,
        repository: &'a Repository,
        query: &'a ChangeQuery,
    ) -> Asked<'a, ChangeList>;

    /// What merging an open change needs on the host now, each as it stands (DEV-204), as far as the host says, and which
    /// checks must pass. What the host can't tell is `unknown`. Read-only; a few calls, the branch's rules kept a while.
    fn merge_rules<'a>(
        &'a self,
        _repository: &'a Repository,
        _change: &'a ChangeRequest,
    ) -> Option<Asked<'a, MergeRules>> {
        None
    }

    /// The repository's open changes, for following them: each one's number, head and whether it comes from a fork, without
    /// caring for the rest. Asked conditionally where the host has ETags, so an unchanged list costs nothing; a host without
    /// leaves it to `list_changes`. At most a hundred, newest change first.
    fn open_changes<'a>(
        &'a self,
        _repository: &'a Repository,
    ) -> Option<Asked<'a, Vec<ListedChange>>> {
        None
    }

    /// What the host has let this connection ask of it so far, and says of its allowance; none where nothing measures it.
    fn allowance(&self) -> Option<Allowance> {
        None
    }

    /// Takes a change out of draft.
    fn mark_ready<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Asked<'a, ChangeRequest>;

    /// Merges a change, because the person said to: never on an agent's own initiative. In `how`'s method, else the first way
    /// the repository allows; refused, as a draft or with checks or reviews it still needs, with the host's own words. Where
    /// its target branch merges through a merge queue, it goes in the queue instead, and comes back open and `queued`: the
    /// host merges it later. With `how.auto`, auto-merge is turned on instead, and it comes back open and `queued` too.
    fn merge<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        how: MergeHow,
    ) -> Asked<'a, ChangeRequest>;

    /// The person's explicit choice to merge without the queue. Rechecks the host's bypass permission and pins the head.
    fn merge_without_queue<'a>(
        &'a self,
        _repository: &'a Repository,
        _change: &'a ChangeRequest,
    ) -> Option<Asked<'a, ChangeRequest>> {
        None
    }

    /// How changes into a branch merge on the host: its queue or train, auto-merge, or plainly. Read when asked; kept a
    /// while.
    fn merge_ways<'a>(
        &'a self,
        repository: &'a Repository,
        target: &'a str,
    ) -> Asked<'a, MergeWays>;

    /// Puts a change in its target's merge queue or merge train at its head: a push since is refused. Comes back open and
    /// `queued`; the host merges it later. Refused, as `rejected`, where `merge_ways` says none. Bitbucket Cloud takes no
    /// head: its merge, on a branch with a queue in use, puts it in instead, so the head is checked just before.
    fn enqueue<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        how: MergeHow,
    ) -> Asked<'a, ChangeRequest>;

    /// Takes a change out of its target's merge queue or train, and turns its auto-merge off, before it merges: it can be put
    /// back. One in neither is left as it is. Refused, as `rejected`, where the host can't from here.
    fn leave_queue<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Asked<'a, ChangeRequest>;

    /// The commit a branch is at on the host now.
    fn branch_head<'a>(&'a self, repository: &'a Repository, branch: &'a str) -> Asked<'a, String>;

    /// Whether the host protects a branch from plain pushes. None where it doesn't say; read-only, one call.
    fn is_protected<'a>(
        &'a self,
        _repository: &'a Repository,
        _branch: &'a str,
    ) -> Option<Asked<'a, bool>> {
        None
    }

    /// Whether a change's branch has a commit in it already: up to date with its target where that is the target's head.
    fn contains<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        sha: &'a str,
    ) -> Asked<'a, bool>;

    /// Who made a commit, as the host knows them: the account it links the commit's author to, a bot or a person; where it
    /// links none, the author as git names them, a bot where the host's own bots sign so. Null where the host names no
    /// author. Read-only, one call.
    fn made_by<'a>(&'a self, repository: &'a Repository, sha: &'a str)
    -> Asked<'a, Option<Person>>;

    /// Whether a change's head now is the merge `update_branch` made from the head `from`, a merge whose first parent is it,
    /// and whose second is `base`, the target's head asked to merge in, where that is known, or a later head of the target.
    /// On GitHub alone, whose update lands in the background; the others know the commit they pushed.
    fn made_from<'a>(
        &'a self,
        _repository: &'a Repository,
        _change: &'a ChangeRequest,
        _from: &'a str,
        _base: Option<&'a str>,
    ) -> Option<Asked<'a, bool>> {
        None
    }

    /// Closes a change without merging it, because the person said to: never on an agent's word. Read back as the host has it
    /// after; one already closed or merged is left as it is.
    fn close_change<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Asked<'a, ChangeRequest>;

    /// Deletes a closed change's branch on the host, where the branch is (a fork's, for one from a fork), because the person
    /// said to. Refused for a change still open; a branch already gone is nothing to do.
    fn delete_branch<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Asked<'a, ()>;

    /// Opens a closed change again, because the person said to or it can be taken back in a step: read back as the host has it
    /// after; one open already is left as it is, and a merged one can't be opened (refused). Where the host has
    /// `capabilities.reopen`; refused elsewhere, as `rejected`.
    fn reopen_change<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Asked<'a, ChangeRequest>;

    /// Gives a change another title, description, or both: what isn't given stays as the host has it, and nothing else of it
    /// changes. Read back as the host has it after.
    fn edit_change<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        edit: &'a ChangeEdit,
    ) -> Asked<'a, ChangeRequest>;

    /// Merges the change's target branch into its branch, so the branch has what the target has since it was made (ADR-081). A
    /// merge commit, never a rebase and never a forced push. It goes only if the branch is still at `expected_head`, the
    /// commit the caller read, so a push made meanwhile is never merged unseen or overwritten (`Moved`). A branch on a fork
    /// is updated where the account may push to it, else `NoAccess`. A conflict is read, never settled (`Conflict`). A change
    /// that isn't open is refused, as `rejected`.
    fn update_branch<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        expected_head: &'a str,
    ) -> Asked<'a, BranchUpdate>;

    /// The checks on a commit. With `strict`, a denied check-run listing isn't hidden behind commit statuses alone (queue
    /// diagnosis needs every job).
    fn checks<'a>(
        &'a self,
        repository: &'a Repository,
        sha: &'a str,
        strict: bool,
    ) -> Asked<'a, Vec<Check>>;

    /// The end of a check's log, or with `whole` all of it. Null for a check the host keeps no log of, such as one another CI
    /// service reported; one it keeps but won't give (refused, expired, out of reach) fails, with why.
    fn check_log<'a>(
        &'a self,
        repository: &'a Repository,
        check: &'a Check,
        whole: bool,
    ) -> Asked<'a, Option<String>>;

    /// A check's file and line messages.
    fn check_annotations<'a>(
        &'a self,
        _repository: &'a Repository,
        _check: &'a Check,
    ) -> Option<Asked<'a, Vec<Annotation>>> {
        None
    }

    /// A job's steps in order, or null for a check that isn't a job with steps.
    fn check_steps<'a>(
        &'a self,
        _repository: &'a Repository,
        _check: &'a Check,
    ) -> Option<Asked<'a, Option<Vec<Step>>>> {
        None
    }

    /// The workflow file a job ran from, at the commit it ran on; null for a check that isn't such a job.
    fn check_workflow<'a>(
        &'a self,
        _repository: &'a Repository,
        _check: &'a Check,
    ) -> Option<Asked<'a, Option<WorkflowFile>>> {
        None
    }

    /// The files a check kept.
    fn check_artifacts<'a>(
        &'a self,
        _repository: &'a Repository,
        _check: &'a Check,
    ) -> Option<Asked<'a, Vec<Artifact>>> {
        None
    }

    /// One of them, to a size.
    fn check_artifact<'a>(
        &'a self,
        _repository: &'a Repository,
        _id: &'a str,
        _max_bytes: usize,
    ) -> Option<Asked<'a, Vec<u8>>> {
        None
    }

    /// What a check the host keeps no log of reported of itself, where it said more than its summary: a GitHub check run's own
    /// summary and text. Null where it said nothing more.
    fn check_report<'a>(
        &'a self,
        _repository: &'a Repository,
        _check: &'a Check,
    ) -> Option<Asked<'a, Option<String>>> {
        None
    }

    /// Runs a check again, as for one that may have failed by chance: true where the host began it again, false where it can't
    /// run that check again. Refused, as `rejected`, where the host has no `capabilities.rerun`, with whose builds they are.
    fn rerun<'a>(&'a self, repository: &'a Repository, check: &'a Check) -> Asked<'a, bool>;

    /// Comments and reviews since a cursor (from the start without one).
    fn activity<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
        cursor: Option<&'a str>,
    ) -> Asked<'a, Activity>;

    /// Replies on a change: in a comment's thread, or in its conversation.
    fn reply<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
        reply: &'a Reply,
    ) -> Asked<'a, Comment>;

    /// How git pushes to a repository.
    fn push_target<'a>(&'a self, repository: &'a Repository) -> Asked<'a, PushTarget>;

    /// Every repository the account can reach, last pushed to first, as far as `paged` follows: its own, its organizations',
    /// groups' or workspaces'.
    fn repositories(&self) -> Asked<'_, Vec<ListedRepository>>;

    /// Whether `repositories` lists all the account has, or fewer, as the connection was let reach them; a host that can't
    /// tell leaves it out.
    fn reach(&self) -> Option<Asked<'_, RepositoryReach>> {
        None
    }

    /// Where the account can make a repository: itself first, where it can, then each it may make one in.
    fn owners(&self) -> Asked<'_, Vec<RepositoryOwner>>;

    /// Makes an empty repository. One of that name there already is refused as `rejected`, with the host's words; one the
    /// account may not make there as `forbidden`.
    fn create_repository<'a>(&'a self, repository: &'a NewHostRepository) -> Asked<'a, Repository>;

    /// A change to review, whoever opened it. Where the host has `capabilities.reviews`; refused elsewhere, as `rejected`.
    fn change_to_review<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
    ) -> Asked<'a, ChangeToReview>;

    /// Posts a review of a change, because the person said to, or their own setting does for their team's changes: never on an
    /// agent's word alone. Where the host has `capabilities.reviews`; refused elsewhere, as `rejected`. A comment on a line
    /// the change doesn't touch is refused by the host, with its words.
    fn post_review<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
        review: &'a NewReview,
    ) -> Asked<'a, PostedReview>;

    /// Uploads a picture for the repository's conversations, and gives the address a comment shows it by. Where the host has
    /// `capabilities.pictures`. The host keeps it for good: nothing takes an upload back.
    fn upload_picture<'a>(
        &'a self,
        _repository: &'a Repository,
        _picture: &'a PictureUpload,
    ) -> Option<Asked<'a, String>> {
        None
    }

    /// Writes a comment in a change's conversation anew, one the account wrote, and reads it back. `not_found` where it was
    /// deleted. Where the host has `capabilities.pictures`.
    fn edit_comment<'a>(
        &'a self,
        _repository: &'a Repository,
        _number: Num,
        _comment_id: &'a str,
        _body: &'a str,
    ) -> Option<Asked<'a, Comment>> {
        None
    }
}
