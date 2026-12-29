//! The fake as a tracker: its issues read, found, filed and changed, and what a test adds to them.

use super::FakeService;
use super::choices::{NO_FIELD, priority_said, statuses_of};
use super::facts::{OPEN_CLOSED, TEAMS};
use super::repositories::key_of;
use super::state::{IssueChanged, State};
use crate::errors::{ConnectorFailed, Reason};
use crate::model::{
    Choice, ChosenField, Container, Issue, IssueChange, IssueComment, IssueField, IssuePage,
    IssueQuery, Mine, NewIssue, NewLink, Priority, PrioritySaid, Started, Status, StatusCategory,
    cant_change, cant_find, page_at, unstarted,
};

/// How many issues of the account's are listed, unless asked for fewer.
const MINE: usize = 50;

/// An issue a test adds: To do and the account's, unless it says.
#[derive(Clone, Debug)]
pub struct FakeIssue {
    /// Its ref: `MER-1`, or `owner/repo#12`.
    pub reference: String,
    /// Its key, where it isn't what its ref says.
    pub key: Option<String>,
    /// Its title.
    pub title: String,
    /// Its description.
    pub body: String,
    /// Whether it is the account's.
    pub assigned: bool,
    /// Where its work stands: To do unless said.
    pub status: Option<Status>,
}

impl FakeIssue {
    /// One of a ref and a title.
    pub fn new(reference: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            reference: reference.into(),
            key: None,
            title: title.into(),
            body: String::new(),
            assigned: true,
            status: None,
        }
    }
}

/// `MER-1`: a key, in any case, as Linear's adapter takes one.
fn is_key(reference: &str) -> bool {
    let Some((team, number)) = reference.split_once('-') else {
        return false;
    };
    team.starts_with(|first: char| first.is_ascii_alphabetic())
        && team.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
}

/// A title in an address: its letters and digits, with a dash between.
fn slug(title: &str) -> String {
    let mut slug = String::new();
    for character in title.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug
}

impl State {
    /// Where issues can be filed: its repositories, by path, then the containers a test added.
    fn filable(&self) -> Vec<Container> {
        let repositories = self.repositories.all().map(|repository| {
            let path = repository.path.join("/");
            Container {
                id: path.clone(),
                key: Some(path.clone()),
                name: path,
            }
        });
        repositories
            .chain(self.containers.iter().cloned())
            .collect()
    }
}

impl FakeService {
    pub(super) async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        self.called("issue").await?;
        let state = self.lock();
        let found = if is_key(reference) {
            state.issue(&reference.to_uppercase())
        } else {
            state.issue(reference)
        };
        found
            .cloned()
            .ok_or_else(|| self.missing(format!("issue {reference}")))
    }

    pub(super) async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        self.called("mine").await?;
        let state = self.lock();
        let within =
            |issue: &Issue| which.container.is_none() || issue.container == which.container;
        let mine = state.issues.iter();
        let mine = mine.filter(|issue| state.assigned.contains(&issue.reference) && within(issue));
        Ok(mine.take(which.limit.unwrap_or(MINE)).cloned().collect())
    }

    /// Every filter as the model means it, a page at a time; one its product can't narrow by is refused, as its adapter would
    /// never be asked it.
    pub(super) async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        self.called("find").await?;
        let refused = self.tracking.unfindable(query);
        if !refused.is_empty() {
            let refused: Vec<&str> = refused.iter().map(|filter| filter.as_str()).collect();
            let why = format!("The fake finds no issues by {}", refused.join(", "));
            return Err(cant_find(self.product, why));
        }
        let state = self.lock();
        let within = query.container.as_ref();
        let within = within.and_then(|id| state.filable().into_iter().find(|one| one.id == *id));
        let is_within = |issue: &Issue| {
            within.as_ref().is_none_or(|within| {
                issue.container.as_ref() == Some(&within.name) || issue.container == within.key
            })
        };
        let account = Some(self.account.id.as_str());
        let mut found = state.issues.clone();
        found.retain(|issue| query.matches(issue, account) && is_within(issue));
        Ok(page_at(&found, query.cursor.as_deref(), query.limit))
    }

    pub(super) async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        self.called("comments").await?;
        let said = self.issue_comments(&issue.reference);
        // `slice(-0)` is all of them.
        let skip = if limit == 0 {
            0
        } else {
            said.len().saturating_sub(limit)
        };
        let comments = said.into_iter().skip(skip).map(|body| IssueComment {
            author: Some(self.me()),
            body,
            at: issue.updated_at.clone(),
        });
        Ok(comments.collect())
    }

    pub(super) async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        self.called("comment").await?;
        let mut state = self.lock();
        let said = state.issue_comments.entry(issue.reference.clone());
        said.or_default().push(body.to_owned());
        Ok(())
    }

    pub(super) async fn link(&self, issue: &Issue, link: &NewLink) -> Result<(), ConnectorFailed> {
        self.called("link").await?;
        let mut state = self.lock();
        let links = state.links.entry(issue.reference.clone());
        links.or_default().push(link.clone());
        Ok(())
    }

    /// Into In Progress from where the tracker has it, as Linear's adapter moves one.
    pub(super) async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        self.called("start").await?;
        let mut state = self.lock();
        let found = state.issue(&issue.reference).unwrap_or(issue).clone();
        if !unstarted(found.status.category) {
            return Ok(Started::left_as_it_is(&found));
        }
        let status = Status {
            name: "In Progress".to_owned(),
            category: StatusCategory::Started,
        };
        let updated_at = state.now();
        state.keep_issue(Issue {
            status: status.clone(),
            updated_at,
            ..found
        });
        Ok(Started {
            moved: true,
            status,
        })
    }

    pub(super) async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        self.called("containers").await?;
        Ok(self.lock().filable())
    }

    pub(super) async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        self.called("choices").await?;
        self.choices_of(field, statuses_of(issue))
    }

    pub(super) async fn choices_in(
        &self,
        container: &str,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        self.called("choicesIn").await?;
        let state = self.lock();
        if !state.filable().iter().any(|one| one.id == container) {
            return Err(self.missing(format!("container {container}")));
        }
        let repository = state.repositories.keyed(&container.to_lowercase());
        let statuses = if repository.is_some() {
            OPEN_CLOSED
        } else {
            TEAMS
        };
        self.choices_of(field, statuses)
    }

    pub(super) async fn update(
        &self,
        issue: &Issue,
        wanted: &IssueChange,
    ) -> Result<Issue, ConnectorFailed> {
        self.called("update").await?;
        if let Some(refused) = self.tracking.unchangeable(wanted) {
            return Err(cant_change(self.product, refused, NO_FIELD));
        }
        let mut state = self.lock();
        let Some(found) = state.issue(&issue.reference).cloned() else {
            return Err(self.missing(format!("issue {}", issue.reference)));
        };
        let Some(after) = self.changed(&mut state, &found, wanted) else {
            return Err(self.failed(Reason::Rejected, "No such status"));
        };
        state.keep_issue(after.clone());
        state.issue_changes.push(IssueChanged {
            reference: found.reference,
            change: wanted.clone(),
        });
        Ok(after)
    }

    pub(super) async fn create(
        &self,
        id: &str,
        draft: &NewIssue,
    ) -> Result<Issue, ConnectorFailed> {
        self.called("create").await?;
        let mut state = self.lock();
        let Some(container) = state.filable().into_iter().find(|one| one.id == id) else {
            return Err(self.missing(format!("container {id}")));
        };
        // As an adapter files only what it sets as it files: the rest is `update`'s, right after.
        let fields = draft.fields.clone().unwrap_or_default();
        let creates = &self.tracking.creates;
        let mut beyond = fields.fields().into_iter();
        if let Some(beyond) = beyond.find(|field| !creates.contains(field)) {
            return Err(self.failed(Reason::Rejected, format!("The fake files no {beyond}")));
        }
        // A repository's issues are numbered `owner/repo#1`, a team's by its key (MER-1).
        let repository = state.repositories.keyed(&id.to_lowercase()).is_some();
        let key = container.key.filter(|_| !repository);
        let mut number = 1;
        let reference = loop {
            let reference = match &key {
                Some(key) => format!("{key}-{number}"),
                None => format!("{id}#{number}"),
            };
            if state.issue(&reference).is_none() {
                break reference;
            }
            number += 1;
        };
        let added = FakeIssue {
            body: draft.body.clone(),
            assigned: false,
            ..FakeIssue::new(reference, &draft.title)
        };
        // A priority where it takes them, as the adapters do; none without.
        let takes = self.tracking.changes.contains(&IssueField::Priority);
        let added = Issue {
            labels: draft.labels.clone(),
            container: Some(container.name),
            priority: draft.priority.filter(|_| takes).map(priority_said),
            ..self.added(&mut state, added, |_| {})
        };
        let filed = self.changed(&mut state, &added, &fields).unwrap_or(added);
        state.keep_issue(filed.clone());
        state.created.push(filed.clone());
        Ok(filed)
    }

    fn added(&self, state: &mut State, input: FakeIssue, with: impl FnOnce(&mut Issue)) -> Issue {
        let at = state.now();
        let FakeIssue {
            reference,
            key,
            title,
            body,
            assigned,
            status,
        } = input;
        let numbered = reference.split_once('#');
        let container = match numbered {
            Some((repository, _)) => repository,
            None => reference.split('-').next().unwrap_or_default(),
        };
        let own_key = numbered.map_or_else(
            || reference.clone(),
            |(_, rest)| format!("#{}", rest.split('#').next().unwrap_or_default()),
        );
        let mut issue = Issue {
            id: format!("issue-{}", state.next_id()),
            key: key.unwrap_or(own_key),
            url: if numbered.is_some() {
                format!(
                    "https://github.com/{}",
                    reference.replacen('#', "/issues/", 1)
                )
            } else {
                format!("https://linear.app/fake/issue/{reference}/{}", slug(&title))
            },
            title,
            body,
            status: status.unwrap_or_else(|| Status {
                name: "Todo".to_owned(),
                category: StatusCategory::Todo,
            }),
            priority: numbered.is_none().then(|| PrioritySaid {
                level: Priority::High,
                name: "High".to_owned(),
            }),
            assignees: if assigned {
                vec![self.me()]
            } else {
                Vec::new()
            },
            labels: Vec::new(),
            container: Some(container.to_owned()),
            updated_at: at.clone(),
            created_at: Some(at),
            project: None,
            milestone: None,
            cycle: None,
            parent: None,
            kind: None,
            due: None,
            estimate: None,
            components: None,
            reference,
        };
        with(&mut issue);
        let mut assignees = issue.assignees.iter();
        if assignees.any(|person| person.id == self.account.id) {
            state.assigned.insert(issue.reference.clone());
        }
        state.keep_issue(issue.clone());
        issue
    }

    /// An issue on the tracker.
    pub fn add_issue(&self, issue: FakeIssue) -> Issue {
        self.add_issue_with(issue, |_| {})
    }

    /// The same, with what else it has, as a tracker reads it: its labels, priority, project, people and the like; when it was
    /// made (`created_at`), the time it was added unless said.
    pub fn add_issue_with(&self, issue: FakeIssue, with: impl FnOnce(&mut Issue)) -> Issue {
        self.added(&mut self.lock(), issue, with)
    }

    /// A place issues can be filed, such as a Linear team (`team-1`, `MER`, Meridian). Its repositories are such places already,
    /// by their path. An issue filed in one is keyed by its key (MER-1), or else numbered in it (`team-1#1`).
    pub fn add_container(&self, container: Container) -> Container {
        let mut state = self.lock();
        let is = |one: &&mut Container| one.id == container.id;
        match state.containers.iter_mut().find(is) {
            Some(had) => had.clone_from(&container),
            None => state.containers.push(container.clone()),
        }
        container
    }

    /// Every issue `create` filed, in order, as it was filed: labels and all, since the fake takes any label.
    pub fn created(&self) -> Vec<Issue> {
        self.lock().created.clone()
    }

    /// Every change `update` made, in order, with the issue's ref.
    pub fn issue_changes(&self) -> Vec<IssueChanged> {
        self.lock().issue_changes.clone()
    }

    /// What was said on an issue.
    pub fn issue_comments(&self, reference: &str) -> Vec<String> {
        let state = self.lock();
        let said = state.issue_comments.get(reference);
        said.cloned().unwrap_or_default()
    }

    /// The links put on an issue.
    pub fn links_on(&self, reference: &str) -> Vec<NewLink> {
        let state = self.lock();
        state.links.get(reference).cloned().unwrap_or_default()
    }

    /// Whether a path is one of its repositories'.
    pub(super) fn has_repository(&self, path: &[String]) -> bool {
        self.lock().repositories.keyed(&key_of(path)).is_some()
    }
}
