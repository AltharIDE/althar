//! What Bitbucket Cloud answers with, and the same as Althar has it.

use althar_kit::js::Pattern;
use serde_json::Value;

use crate::dates::{date_parse, iso};
use crate::errors::ConnectorFailed;
use crate::json::{Fields, Num};
use crate::model::{ChangeRequest, ChangeState, ListedChange, Person, Repository, ReviewDecision};
use crate::shape::{Misread, Shape, left_out, needed, shape};

/// A list Bitbucket answers with: one page of it, and where the next is.
pub(super) struct Listed<T> {
    pub(super) values: Vec<T>,
    pub(super) next: Option<String>,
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
            next: left_out::<Option<String>>(&fields, "next")?.flatten(),
        })
    }
}

/// One where nothing of the next page is asked.
pub(super) struct Values<T>(pub(super) Vec<T>);

impl<T: Shape> Shape for Values<T> {
    fn named() -> String {
        Fields::named()
    }

    fn is(value: &Value) -> bool {
        value.is_object()
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        needed(&Fields::inside(value)?, "values").map(Self)
    }
}

shape! {
    pub(super) struct User {
        uuid?: String,
        display_name?: Option<String>,
        // An app's user, such as a bot, has none.
        nickname?: Option<String>,
        kind("type")?: String,
    }

    pub(super) struct Commit { hash: String }
    pub(super) struct Branch { name: String }
    pub(super) struct FullName { full_name: String }
    pub(super) struct Href { href: String }
    pub(super) struct Page { html: Href }
    pub(super) struct PerhapsPage { html?: Href }

    pub(super) struct RepositoryAnswer {
        uuid: String,
        full_name: String,
        name: String,
        // An empty repository has no main branch yet.
        mainbranch?: Option<Branch>,
        links: Page,
        // The repository it was forked from, given only for a fork.
        parent?: Option<FullName>,
    }

    /// The account's own permission on a repository.
    pub(super) struct Permission {
        permission: String,
        repository: FullName,
    }

    pub(super) struct Source {
        branch: Branch,
        // The head, by its first twelve characters, which git and Bitbucket both take.
        commit?: Option<Commit>,
        // The repository the branch is on: a fork's, for a branch from one; null where the fork is gone.
        repository?: Option<FullName>,
    }

    pub(super) struct Destination {
        branch: Branch,
        commit?: Commit,
    }

    pub(super) struct Participant {
        approved?: bool,
        state?: Option<String>,
    }

    pub(super) struct PullAnswer {
        merge_commit?: Option<Commit>,
        id: Num,
        title: String,
        description?: Option<String>,
        state: String,
        draft?: bool,
        source: Source,
        destination: Destination,
        author?: Option<User>,
        reviewers?: Vec<User>,
        // Who took part, and how each left it: given in a list only when asked for.
        participants?: Vec<Participant>,
        close_source_branch?: bool,
        links: Page,
        updated_on: Moment,
    }
}

althar_kit::js::patterns! {
    /// A second's fraction, past its thousandths.
    FRACTION = new(r"\.\d{3}\d+");
}

/// A time as the model keeps it: Bitbucket's carry microseconds and an offset. None where it is no time.
pub fn time_as_kept(at: &str) -> Option<String> {
    let fraction: &Pattern = &FRACTION;
    let thousandths = fraction.find(at).and_then(|(from, to)| {
        // The point and three digits.
        Some(format!("{}{}", at.get(..from + 4)?, at.get(to..)?))
    });
    iso(date_parse(thousandths.as_deref().unwrap_or(at))?)
}

/// A time of an answer: one that is no time makes it an answer that can't be read.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Moment {
    /// As Bitbucket said it.
    pub(super) said: String,
    /// As the model keeps it.
    pub(super) at: String,
}

impl Shape for Moment {
    fn named() -> String {
        String::named()
    }

    fn is(value: &Value) -> bool {
        String::is(value)
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let said = String::inside(value)?;
        let at = time_as_kept(&said).ok_or_else(|| Misread::of("Invalid time value"))?;
        Ok(Self { said, at })
    }
}

/// Whether two names for a commit are one: Bitbucket gives twelve characters, git forty.
pub(super) fn same_commit(a: &str, b: &str) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// A string in Bitbucket's query language.
pub(super) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A repository's path, its workspace then its own name.
pub(super) fn path_of(path: &str) -> Vec<String> {
    path.split('/').map(str::to_owned).collect()
}

/// Someone Bitbucket says nothing of.
pub(super) fn ghost() -> Person {
    Person {
        id: "ghost".to_owned(),
        login: "ghost".to_owned(),
        name: None,
        bot: false,
    }
}

impl User {
    pub(super) fn person(&self) -> Person {
        let name = self.display_name.clone().flatten();
        let id = self.uuid.clone();
        let login = self.nickname.clone().flatten();
        let login = login.or_else(|| name.clone()).or_else(|| id.clone());
        let ghost = || "ghost".to_owned();
        Person {
            id: id.unwrap_or_else(ghost),
            login: login.unwrap_or_else(ghost),
            name,
            bot: self.kind.as_deref() == Some("app_user"),
        }
    }
}

/// Someone, or a ghost where they aren't said.
pub(super) fn person_of(user: Option<&User>) -> Person {
    user.map_or_else(ghost, User::person)
}

/// What a pull request changes, from its diff's stat.
#[derive(Clone, Copy)]
pub(super) struct Size {
    pub(super) additions: f64,
    pub(super) deletions: f64,
    pub(super) files: Num,
}

impl PullAnswer {
    pub(super) fn is_open(&self) -> bool {
        self.state == "OPEN"
    }

    /// The commit its branch is on.
    pub(super) fn head(&self) -> Option<&String> {
        self.source
            .commit
            .iter()
            .flatten()
            .next()
            .map(|head| &head.hash)
    }

    pub(super) fn author(&self) -> Option<&User> {
        self.author.iter().flatten().next()
    }

    /// It as Althar has a change. Bitbucket counts lines only file by file, in the diff's stat, which only reading one pull
    /// request asks for.
    pub(super) fn change(
        &self,
        repository: &Repository,
        size: Option<Size>,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let merge_commit = self.merge_commit.iter().flatten().next();
        // Declined, or superseded by another, is closed.
        let state = match self.state.as_str() {
            "MERGED" => ChangeState::Merged,
            "OPEN" => ChangeState::Open,
            _ => ChangeState::Closed,
        };
        let merged = merge_commit.filter(|_| state == ChangeState::Merged);
        // Where its branch is: the repository's own, a fork's, or a fork that is gone.
        let own = repository.path.join("/").to_lowercase();
        let on = self.source.repository.as_ref().map(|on| match on {
            None => Some(Vec::new()),
            Some(on) if on.full_name.to_lowercase() == own => None,
            Some(on) => Some(path_of(&on.full_name)),
        });
        Ok(ChangeRequest {
            // Numbers are only the repository's own, so the repository names it too.
            id: format!("{}:{}", repository.id, self.id),
            number: self.id,
            title: self.title.clone(),
            body: self.description.clone().flatten().unwrap_or_default(),
            url: self.links.html.href.clone(),
            state,
            draft: self.draft == Some(true),
            source: self.source.branch.name.clone(),
            target: self.destination.branch.name.clone(),
            head_sha: self.head().cloned(),
            merge_commit: merged.map(|commit| Some(commit.hash.clone())),
            author: self.author().map(User::person),
            additions: size.map(|size| Num(size.additions)),
            deletions: size.map(|size| Num(size.deletions)),
            changed_files: size.map(|size| size.files),
            updated_at: self.updated_on.at.clone(),
            conflicts: None,
            head_repository: on,
            maintainer_edits: None,
            queued: None,
            left_queue: None,
            queue_sha: None,
            queue_error: None,
            queue_unconfirmed: None,
            auto_merge: None,
        })
    }

    /// It as a list gives it: where its participants left it, and no word of its checks, which a list doesn't say.
    pub(super) fn listed(&self, repository: &Repository) -> Result<ListedChange, ConnectorFailed> {
        let said = || self.participants.iter().flatten();
        let left =
            |one: &Participant, state: &str| one.state.iter().flatten().any(|at| at == state);
        let decision = if said().any(|one| left(one, "changes_requested")) {
            Some(ReviewDecision::ChangesRequested)
        } else if said().any(|one| one.approved == Some(true) || left(one, "approved")) {
            Some(ReviewDecision::Approved)
        } else {
            None
        };
        Ok(ListedChange {
            change: ChangeRequest {
                // Never read from a list: what it says is read with the pull request.
                body: String::new(),
                ..self.change(repository, None)?
            },
            fork_owner: None,
            review_decision: decision,
            checks: None,
            // Bitbucket doesn't say when one merged or closed.
            ended_at: None,
        })
    }
}
