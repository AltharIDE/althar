//! What GitHub answers, over REST, as far as Althar reads it, and what a person and a pull request in it are.

use serde_json::Value;

use crate::json::Num;
use crate::model::{ChangeRequest, ChangeState, ChangeToReview, Person};
use crate::shape::{Either, shape};

shape! {
    pub(super) struct User {
        id: Num,
        login: String,
        name?: Option<String>,
        kind("type")?: String,
    }

    pub(super) struct Pushes {
        push?: bool,
    }

    /// A repository GitHub names in another's answer, a fork's parent or source, with the addresses to clone it by.
    pub(super) struct NamedRepository {
        full_name: String,
        clone_url?: String,
        ssh_url?: String,
    }

    pub(super) struct RepositoryAnswer {
        id: Num,
        full_name: String,
        default_branch: String,
        html_url: String,
        // Whether it is a fork, and the repository it was forked from, which GitHub gives on a read of the repository alone.
        fork?: bool,
        parent?: NamedRepository,
        // A fork of a fork's root.
        source?: NamedRepository,
        permissions?: Pushes,
        // Said only to someone who can push; anyone else can't merge anyway.
        allow_squash_merge?: bool,
        allow_merge_commit?: bool,
        allow_rebase_merge?: bool,
    }

    pub(super) struct FullName {
        full_name: String,
    }

    pub(super) struct Head {
        reference("ref"): String,
        sha: String,
        repo?: Option<FullName>,
    }

    pub(super) struct Base {
        reference("ref"): String,
        sha?: String,
        repo?: Option<FullName>,
    }

    pub(super) struct PullAnswer {
        merge_commit_sha?: Option<String>,
        id: Num,
        node_id: String,
        number: Num,
        title: String,
        body?: Option<String>,
        html_url: String,
        state: String,
        draft?: bool,
        merged_at?: Option<String>,
        maintainer_can_modify?: bool,
        // The repository each side is on: a fork's, for a branch from one; null where the fork is gone.
        head: Head,
        base: Base,
        user?: Option<User>,
        author_association?: String,
        additions?: Num,
        deletions?: Num,
        changed_files?: Num,
        // Worked out in the background: null until GitHub has, and said only when one pull request is read.
        mergeable?: Option<bool>,
        mergeable_state?: Option<String>,
        // Auto-merge as it stands: null where it is off, said only when one pull request is read.
        auto_merge?: Option<Value>,
        updated_at: String,
    }

    /// How far a commit is behind the base it is compared with, in commits.
    pub(super) struct Behind {
        behind_by: Num,
    }

    pub(super) struct CommentAnswer {
        id: Num,
        user: Option<User>,
        author_association?: String,
        body?: Option<String>,
        updated_at: String,
        html_url?: Option<String>,
        path?: String,
        line?: Option<Num>,
        original_line?: Option<Num>,
        in_reply_to_id?: Num,
    }

    pub(super) struct ReviewAnswer {
        id: Num,
        user: Option<User>,
        author_association?: String,
        body?: Option<String>,
        state: String,
        submitted_at?: Option<String>,
        html_url?: Option<String>,
    }

    pub(super) struct LabelAnswer {
        name?: Option<String>,
    }

    pub(super) struct MilestoneAnswer {
        number: Num,
        title: String,
    }

    pub(super) struct NameAnswer {
        name: String,
    }

    pub(super) struct IssueAnswer {
        id: Num,
        node_id: String,
        number: Num,
        title: String,
        body?: Option<String>,
        html_url: String,
        state: String,
        state_reason?: Option<String>,
        assignees?: Option<Vec<User>>,
        labels?: Vec<Either<String, LabelAnswer>>,
        milestone?: Option<MilestoneAnswer>,
        // GitHub's issue types, an organisation's; Enterprise Server before them says nothing of one.
        kind("type")?: Option<NameAnswer>,
        // How many comments it has.
        comments?: Num,
        pull_request?: Value,
        repository_url?: String,
        updated_at: String,
        created_at?: String,
    }

    /// A comment on an issue, as GitHub lists them: who wrote it, what it says, and when.
    pub(super) struct IssueCommentAnswer {
        user: Option<User>,
        body?: Option<String>,
        created_at: String,
    }

    pub(super) struct ShaAnswer {
        sha: String,
    }

    /// A commit's parents.
    pub(super) struct ParentsAnswer {
        parents: Vec<ShaAnswer>,
    }
}

/// Whether GitHub says an author can write to the repository: its owner, a member of its organisation, or a collaborator.
pub(super) fn member_of(association: Option<&str>) -> bool {
    matches!(association, Some("OWNER" | "MEMBER" | "COLLABORATOR"))
}

impl User {
    pub(super) fn is_bot(&self) -> bool {
        self.kind.as_deref() == Some("Bot") || self.login.ends_with("[bot]")
    }

    pub(super) fn person(&self) -> Person {
        Person {
            id: self.id.to_string(),
            login: self.login.clone(),
            name: self.name.clone().flatten(),
            bot: self.is_bot(),
        }
    }
}

/// Who wrote something; GitHub's ghost where their account is gone.
pub(super) fn person_of(user: Option<&User>) -> Person {
    let ghost = || Person {
        id: "ghost".to_owned(),
        login: "ghost".to_owned(),
        name: None,
        bot: false,
    };
    user.map_or_else(ghost, User::person)
}

/// `owner/name`, in its parts.
pub(super) fn path_of(full_name: &str) -> Vec<String> {
    full_name.split('/').map(str::to_owned).collect()
}

impl PullAnswer {
    /// The repository its branch is on, as `ChangeRequest::head_repository` says it; none where GitHub doesn't say.
    fn head_repository(&self) -> Option<Option<Vec<String>>> {
        let base = self.base.repo.iter().flatten().next();
        let base = base.map(|base| base.full_name.to_lowercase());
        let head = self.head.repo.as_ref()?;
        Some(match head {
            None => Some(Vec::new()),
            Some(head) if Some(head.full_name.to_lowercase()) == base => None,
            Some(head) => Some(path_of(&head.full_name)),
        })
    }

    /// It as Althar has a change.
    pub(super) fn change(&self) -> ChangeRequest {
        let merged = self.merged_at.iter().flatten().next().is_some();
        let landed = self.merge_commit_sha.clone().flatten();
        // Not mergeable, or `dirty`, is GitHub's way of saying the merge conflicts.
        let mergeable = self.mergeable.flatten();
        let dirty = self.mergeable_state.iter().flatten().next();
        let conflicts = if mergeable == Some(false) || dirty.is_some_and(|state| state == "dirty") {
            Some(true)
        } else {
            mergeable.map(|_| false)
        };
        ChangeRequest {
            id: self.node_id.clone(),
            number: self.number,
            title: self.title.clone(),
            body: self.body.clone().flatten().unwrap_or_default(),
            url: self.html_url.clone(),
            state: if merged {
                ChangeState::Merged
            } else if self.state == "open" {
                ChangeState::Open
            } else {
                ChangeState::Closed
            },
            draft: self.draft == Some(true),
            source: self.head.reference.clone(),
            target: self.base.reference.clone(),
            head_sha: Some(self.head.sha.clone()),
            merge_commit: landed.filter(|_| merged).map(Some),
            author: self.user.iter().flatten().next().map(User::person),
            additions: self.additions,
            deletions: self.deletions,
            changed_files: self.changed_files,
            updated_at: self.updated_at.clone(),
            conflicts,
            head_repository: self.head_repository(),
            maintainer_edits: self.maintainer_can_modify,
            queued: None,
            left_queue: None,
            queue_sha: None,
            queue_error: None,
            queue_unconfirmed: None,
            auto_merge: self.auto_merge.as_ref().map(Option::is_some),
        }
    }

    /// It to review, whoever opened it: whether GitHub names its author one of the repository's people, and the fork its
    /// branch is on (one GitHub no longer has is a fork all the same, with no path).
    pub(super) fn to_review(&self) -> ChangeToReview {
        ChangeToReview {
            change: self.change(),
            member: member_of(self.author_association.as_deref()),
            fork: self.head_repository().flatten(),
            base_sha: self.base.sha.clone(),
        }
    }
}
