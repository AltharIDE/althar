//! What Bitbucket Data Center answers with, and the same as Althar has it.

use serde_json::Value;

use super::{key_of, slug_of};
use crate::dates::iso;
use crate::errors::ConnectorFailed;
use crate::json::{Fields, Num};
use crate::model::{ChangeRequest, ChangeState, ListedChange, Person, Repository, ReviewDecision};
use crate::shape::{Misread, Shape, left_out, needed, shape};

/// One page of a list Data Center answers with, and where the next starts.
pub(super) struct Listed<T> {
    pub(super) values: Vec<T>,
    pub(super) last: Option<bool>,
    next: Option<Num>,
}

impl<T: Shape> Shape for Listed<T> {
    fn named() -> String {
        Fields::named()
    }

    fn is(value: &Value) -> bool {
        value.is_object()
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let fields = Fields::inside(value)?;
        Ok(Self {
            values: needed(&fields, "values")?,
            last: left_out(&fields, "isLastPage")?,
            next: left_out::<Option<Num>>(&fields, "nextPageStart")?.flatten(),
        })
    }
}

impl<T> Listed<T> {
    /// Where the page after it starts; none where it is the last.
    pub(super) fn next(&self) -> Option<Num> {
        self.next.filter(|_| self.last == Some(false))
    }
}

shape! {
    pub(super) struct UserAnswer {
        id: Num,
        name: String,
        display("displayName")?: Option<String>,
        // A service account, such as a project's access token, is SERVICE.
        kind("type")?: String,
    }

    pub(super) struct Href { href: String }
    pub(super) struct OwnLinks { own("self")?: Vec<Href> }
    pub(super) struct CloneLinks { clone?: Vec<Href> }
    pub(super) struct ProjectKey { key: String }

    /// The repository another was forked from.
    pub(super) struct Origin {
        slug: String,
        project: ProjectKey,
        // Its addresses to clone it by, over HTTP (with scm/) and SSH.
        links?: CloneLinks,
    }

    pub(super) struct RepositoryAnswer {
        id: Num,
        slug: String,
        name: String,
        project: ProjectKey,
        links?: OwnLinks,
        // Given only for a fork.
        origin?: Option<Origin>,
    }

    pub(super) struct RepositoryAt { slug: String, project: ProjectKey }

    pub(super) struct RefAnswer {
        id: String,
        display("displayId"): String,
        latest("latestCommit")?: Option<String>,
        repository: RepositoryAt,
    }

    pub(super) struct AuthorAnswer { user: UserAnswer }

    /// Each reviewer, and how they left it: APPROVED, NEEDS_WORK, or UNAPPROVED.
    pub(super) struct Reviewer {
        user: UserAnswer,
        status?: String,
    }

    pub(super) struct MergeCommit { id: String }
    pub(super) struct MergeResult { outcome: String, current?: bool }

    /// Whether it would merge cleanly, as Data Center last worked it out: `current` false is from before a branch moved.
    pub(super) struct Properties {
        merge_commit("mergeCommit")?: MergeCommit,
        merge_result("mergeResult")?: MergeResult,
    }

    pub(super) struct PullAnswer {
        id: Num,
        version: Num,
        title: String,
        description?: Option<String>,
        state: String,
        // Since 8.18.
        draft?: bool,
        from("fromRef"): RefAnswer,
        to("toRef"): RefAnswer,
        author?: Option<AuthorAnswer>,
        reviewers?: Vec<Reviewer>,
        links?: OwnLinks,
        properties?: Properties,
        updated("updatedDate"): Moment,
        // As it merged, too.
        closed("closedDate")?: Option<Moment>,
    }
}

/// A time of an answer: Data Center's are milliseconds. One past what a time can be makes it an answer that can't be read.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Moment {
    pub(super) millis: Num,
    /// As the model keeps it.
    pub(super) at: String,
}

impl Shape for Moment {
    fn named() -> String {
        Num::named()
    }

    fn is(value: &Value) -> bool {
        Num::is(value)
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let millis = Num::inside(value)?;
        let at = iso(millis.0 as i64).ok_or_else(|| Misread::of("Invalid time value"))?;
        Ok(Self { millis, at })
    }
}

impl UserAnswer {
    pub(super) fn person(&self) -> Person {
        Person {
            id: self.id.to_string(),
            login: self.name.clone(),
            name: self.display.clone().flatten(),
            bot: self.kind.as_deref() == Some("SERVICE"),
        }
    }
}

impl OwnLinks {
    /// Its page.
    pub(super) fn page(links: Option<&Self>) -> Option<&String> {
        let own = links?.own.as_ref()?;
        own.first().map(|link| &link.href)
    }
}

/// Whether a ref is in a repository.
pub(super) fn within(repository: &Repository, reference: &RefAnswer) -> bool {
    let on = &reference.repository;
    on.project.key.to_lowercase() == key_of(repository).to_lowercase()
        && on.slug == slug_of(repository)
}

impl PullAnswer {
    pub(super) fn is_open(&self) -> bool {
        self.state == "OPEN"
    }

    /// The commit its branch is on.
    pub(super) fn head(&self) -> Option<&String> {
        self.from.latest.iter().flatten().next()
    }

    /// Who opened it.
    pub(super) fn author(&self) -> Option<&UserAnswer> {
        self.author
            .iter()
            .flatten()
            .next()
            .map(|author| &author.user)
    }

    /// Whether it conflicts with its target: nothing where that is out of date or unknown.
    fn conflicts(&self) -> Option<bool> {
        let result = self.properties.as_ref()?.merge_result.as_ref()?;
        match result.outcome.as_str() {
            _ if result.current == Some(false) => None,
            "CONFLICTED" => Some(true),
            "CLEAN" => Some(false),
            _ => None,
        }
    }

    /// Where its branch is, by its project and slug.
    pub(super) fn source_path(&self) -> Vec<String> {
        let on = &self.from.repository;
        vec![on.project.key.clone(), on.slug.clone()]
    }

    /// It as Althar has a change. Data Center counts neither lines nor files on a pull request.
    pub(super) fn change(&self, repository: &Repository) -> Result<ChangeRequest, ConnectorFailed> {
        let state = match self.state.as_str() {
            "MERGED" => ChangeState::Merged,
            "OPEN" => ChangeState::Open,
            _ => ChangeState::Closed,
        };
        let properties = self.properties.as_ref();
        let merged = properties.and_then(|known| known.merge_commit.as_ref());
        let merged = merged.filter(|_| state == ChangeState::Merged);
        let page = OwnLinks::page(self.links.as_ref()).cloned();
        let own = within(repository, &self.from);
        Ok(ChangeRequest {
            // Numbers are only the repository's own, so the repository names it too.
            id: format!("{}:{}", repository.id, self.id),
            number: self.id,
            title: self.title.clone(),
            body: self.description.clone().flatten().unwrap_or_default(),
            url: page
                .unwrap_or_else(|| format!("{}/pull-requests/{}", repository.web_url, self.id)),
            state,
            draft: self.draft == Some(true),
            source: self.from.display.clone(),
            target: self.to.display.clone(),
            head_sha: self.head().cloned(),
            merge_commit: merged.map(|commit| Some(commit.id.clone())),
            author: self.author().map(UserAnswer::person),
            additions: None,
            deletions: None,
            changed_files: None,
            updated_at: self.updated.at.clone(),
            conflicts: self.conflicts(),
            head_repository: Some((!own).then(|| self.source_path())),
            maintainer_edits: None,
            queued: None,
            left_queue: None,
            queue_sha: None,
            queue_error: None,
            queue_unconfirmed: None,
            auto_merge: None,
        })
    }

    /// It as a list gives it: where its reviewers left it, and no word of its checks, which a list doesn't say.
    pub(super) fn listed(&self, repository: &Repository) -> Result<ListedChange, ConnectorFailed> {
        let left = |status: &str| {
            let mut reviewers = self.reviewers.iter().flatten();
            reviewers.any(|one| one.status.as_deref() == Some(status))
        };
        let decision = if left("NEEDS_WORK") {
            Some(ReviewDecision::ChangesRequested)
        } else if left("APPROVED") {
            Some(ReviewDecision::Approved)
        } else {
            None
        };
        let own = within(repository, &self.from);
        Ok(ListedChange {
            change: ChangeRequest {
                // Never read from a list: what it says is read with the pull request.
                body: String::new(),
                ..self.change(repository)?
            },
            fork_owner: (!own).then(|| self.from.repository.project.key.clone()),
            review_decision: decision,
            checks: None,
            ended_at: self
                .closed
                .iter()
                .flatten()
                .next()
                .map(|ended| ended.at.clone()),
        })
    }
}
