//! GitHub's issues as a tracker's: read, listed, filed and commented on, and what their fields can be set to.

use serde_json::{Value, json};

use super::answers::{IssueAnswer, IssueCommentAnswer, NameAnswer, User, person_of};
use super::find::{issue_states, same};
use super::{GitHub, PRODUCT, failed};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields, number_in};
use crate::model::{
    Choice, ChosenField, Container, Issue, IssueComment, IssueField, Mine, NewIssue, NewLink,
    Started, Status, StatusCategory, cant_change,
};
use crate::products::escapes::encode_component;
use crate::shape::{Either, shape};

/// How many of the account's issues are listed where it isn't said.
const MINE: usize = 50;

/// The project boards of a repository's owner, a user's or an organisation's, and whether each is closed: GraphQL alone lists
/// them.
const PROJECTS: &str = "query($owner: String!) {
  repositoryOwner(login: $owner) {
    ... on ProjectV2Owner { projectsV2(first: 100) { nodes { id number title closed } } }
  }
}";

/// The project boards an issue is on, by its item on each.
const PROJECT_ITEMS: &str = "query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) { projectItems(first: 100) { nodes { id project { id } } } }
  }
}";

shape! {
    /// A project board.
    pub(super) struct Board {
        id: String,
        number: Num,
        title: String,
        closed: bool,
    }

    struct Boards { nodes: Vec<Option<Board>> }
    struct BoardOwner { boards("projectsV2")?: Boards }
    struct BoardsAnswer { owner("repositoryOwner"): Option<BoardOwner> }

    pub(super) struct Id { id: String }

    /// An issue's place on a board.
    pub(super) struct BoardItem {
        id: String,
        project: Id,
    }

    struct Items { nodes: Vec<Option<BoardItem>> }
    struct OnBoards { items("projectItems"): Items }
    struct IssueIn { issue: Option<OnBoards> }
    struct ItemsAnswer { repository: Option<IssueIn> }

    /// An organisation's issue type, and whether it is turned on.
    struct IssueType {
        name: String,
        is_enabled?: bool,
    }

    struct OpenMilestone {
        number: Num,
        title: String,
    }

    /// A repository the account is on, and whether an issue can be filed there.
    struct Listed {
        full_name: String,
        has_issues?: bool,
        archived?: bool,
    }
}

althar_kit::js::patterns! {
    /// `owner/repo#12`: the ref GitHub's issues go by.
    ISSUE_REF = new(r"^([^/\s]+)\/([^#\s]+)#(\d+)$");
    /// `owner/repo`: a repository, where an issue is filed.
    REPOSITORY_REF = new(r"^([^/\s]+)\/([^/#\s]+)$");
}

/// A repository, by its owner and name.
pub(super) struct Named<'a> {
    pub(super) owner: &'a str,
    pub(super) name: &'a str,
}

impl<'a> Named<'a> {
    /// `owner/name` as a repository, or the words for what isn't one.
    pub(super) fn repository(container: &'a str) -> Result<Self, ConnectorFailed> {
        if let Some([_, Some(owner), Some(name)]) = REPOSITORY_REF.exec::<3>(container) {
            return Ok(Self { owner, name });
        }
        let message = format!("Not a GitHub repository: {container}");
        Err(failed(Reason::NotFound, message))
    }
}

/// A ref's repository, and its number in it; none for what is no GitHub issue's.
pub(super) fn issue_ref(reference: &str) -> Option<(Named<'_>, Num)> {
    let [_, owner, name, number] = ISSUE_REF.exec::<4>(reference)?;
    let (owner, name) = (owner?, name?);
    Some((Named { owner, name }, Num(number_in(number?)?)))
}

/// The same, or the words for what isn't one.
pub(super) fn parsed(reference: &str) -> Result<(Named<'_>, Num), ConnectorFailed> {
    let message = || format!("Not a GitHub issue: {reference}");
    issue_ref(reference).ok_or_else(|| failed(Reason::NotFound, message()))
}

/// Why GitHub refuses a field its issues haven't, in words an agent can pass on: a project board's fields are the board's
/// own.
pub(super) fn no_field(field: IssueField) -> Option<&'static str> {
    Some(match field {
        IssueField::Priority => {
            "GitHub’s issues have no priority; a project board’s field is the board’s own"
        }
        IssueField::Cycle => {
            "GitHub’s issues have no cycles; a project board’s iteration field is the board’s own"
        }
        IssueField::Estimate => {
            "GitHub’s issues have no estimate; a project board’s number field is the board’s own"
        }
        IssueField::Components => {
            "GitHub’s issues have no components; labels are the nearest it has"
        }
        IssueField::Due => {
            "GitHub’s issues have no due date; a project board’s date field is the board’s own"
        }
        _ => return None,
    })
}

fn choice(id: String, name: String) -> Choice {
    Choice {
        id,
        name,
        also: None,
        within: None,
    }
}

impl IssueAnswer {
    /// Whether it is a pull request, which GitHub lists among issues.
    pub(super) fn is_pull(&self) -> bool {
        self.pull_request.is_some()
    }

    /// It as Althar has an issue, in its repository.
    pub(super) fn issue(&self, owner: &str, name: &str) -> Issue {
        let container = format!("{owner}/{name}");
        let reason = self.state_reason.iter().flatten().next();
        let (status, category) = match (self.state.as_str(), reason.map(String::as_str)) {
            ("open", _) => ("Open", StatusCategory::Todo),
            (_, Some("not_planned" | "duplicate")) => {
                ("Closed as not planned", StatusCategory::Cancelled)
            }
            _ => ("Closed", StatusCategory::Done),
        };
        let label = |label: &Either<String, super::answers::LabelAnswer>| match label {
            Either::A(name) => Some(name.clone()),
            Either::B(label) => label.name.clone().flatten(),
        };
        let milestone = self.milestone.as_ref().map(|milestone| {
            milestone.as_ref().map(|milestone| crate::model::Named {
                id: milestone.number.to_string(),
                name: milestone.title.clone(),
            })
        });
        let assignees = self.assignees.iter().flatten().flatten();
        Issue {
            id: self.id.to_string(),
            reference: format!("{container}#{}", self.number),
            key: format!("#{}", self.number),
            title: self.title.clone(),
            body: self.body.clone().flatten().unwrap_or_default(),
            url: self.html_url.clone(),
            status: Status {
                name: status.to_owned(),
                category,
            },
            priority: None,
            assignees: assignees.map(User::person).collect(),
            labels: self.labels.iter().flatten().filter_map(label).collect(),
            container: Some(container),
            updated_at: self.updated_at.clone(),
            created_at: self.created_at.clone(),
            project: None,
            // Absent where GitHub says nothing of them, as Enterprise Server before issue types.
            milestone,
            cycle: None,
            parent: None,
            kind: self
                .kind
                .as_ref()
                .map(|kind| kind.as_ref().map(|kind| kind.name.clone())),
            due: None,
            estimate: None,
            components: None,
        }
    }

    /// An issue GitHub listed, in the repository its `repository_url` names, where none is given.
    pub(super) fn listed(&self, container: Option<&str>) -> Issue {
        if let Some(container) = container {
            let mut parts = container.split('/');
            let mut part = || parts.next().unwrap_or_default();
            return self.issue(part(), part());
        }
        let at = self.repository_url.as_deref().unwrap_or_default();
        let (before, name) = at.rsplit_once('/').unwrap_or(("", at));
        let owner = before.rsplit('/').next().unwrap_or_default();
        self.issue(owner, name)
    }
}

impl GitHub {
    /// Where an issue is in the API, by its ref.
    pub(super) fn issue_at(&self, reference: &str) -> Result<String, ConnectorFailed> {
        let (Named { owner, name }, number) = parsed(reference)?;
        Ok(format!("{}/issues/{number}", self.repo(&[owner, name])))
    }

    /// An issue as GitHub answers, and as Althar has it.
    pub(super) async fn read_issue(
        &self,
        reference: &str,
    ) -> Result<(IssueAnswer, Issue), ConnectorFailed> {
        let (Named { owner, name }, _) = parsed(reference)?;
        let answer: IssueAnswer = self.http.get(&self.issue_at(reference)?).await?;
        let issue = answer.issue(owner, name);
        Ok((answer, issue))
    }

    pub(super) async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        Ok(self.read_issue(reference).await?.1)
    }

    pub(super) async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        let limit = which.limit.unwrap_or(MINE);
        let me = self.account().await?;
        let container = which.container.as_deref();
        let at = match container {
            None => format!(
                "{}/issues?filter=assigned&state=open&sort=updated&per_page={limit}",
                self.api
            ),
            Some(container) => format!(
                "{}/issues?assignee={}&state=open&sort=updated&per_page={limit}",
                self.repo(&container.split('/').collect::<Vec<_>>()),
                encode_component(&me.login)
            ),
        };
        let issues: Vec<IssueAnswer> = self.http.get(&at).await?;
        let issues = issues.iter().filter(|issue| !issue.is_pull());
        Ok(issues.map(|issue| issue.listed(container)).collect())
    }

    /// An issue's latest comments, oldest first. GitHub lists them oldest first, a hundred to a page at most, so the issue's
    /// count of them says which pages hold the latest: at most two, for at most a hundred.
    pub(super) async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        let at = self.issue_at(&issue.reference)?;
        let wanted = limit.min(100);
        let now: IssueAnswer = self.http.get(&at).await?;
        // A count of an issue's comments is a whole number, far below what a `usize` holds.
        let count = now.comments.unwrap_or_default().0 as usize;
        if wanted == 0 || count == 0 {
            return Ok(Vec::new());
        }
        let first = (count - wanted.min(count)) / 100 + 1;
        let mut all: Vec<IssueCommentAnswer> = Vec::new();
        for page in first..=count.div_ceil(100) {
            let at = format!("{at}/comments?per_page=100&page={page}");
            all.extend(self.http.get::<Vec<IssueCommentAnswer>>(&at).await?);
        }
        let comment = |comment: IssueCommentAnswer| IssueComment {
            author: comment.user.as_ref().map(|user| person_of(Some(user))),
            body: comment.body.flatten().unwrap_or_default(),
            at: comment.created_at,
        };
        let latest = all.len().saturating_sub(wanted);
        Ok(all.into_iter().skip(latest).map(comment).collect())
    }

    pub(super) async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        let at = format!("{}/comments", self.issue_at(&issue.reference)?);
        let body = json!({ "body": body });
        self.http.json::<Value>("POST", &at, Some(&body)).await?;
        Ok(())
    }

    /// GitHub's issues have no links: the pull request's mention of the issue links the two.
    pub(super) async fn link(
        &self,
        _issue: &Issue,
        _link: &NewLink,
    ) -> Result<(), ConnectorFailed> {
        Ok(())
    }

    /// An issue is open or closed: a project board's Status is that board's own, so a started one is left as it is.
    pub(super) async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        Ok(Started::left_as_it_is(issue))
    }

    /// The repositories the account is on, last pushed to first; one archived, or with its issues turned off, takes none.
    pub(super) async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        let at = format!("{}/user/repos?per_page=100&sort=pushed&page=", self.api);
        let found: Vec<Listed> = self.pages(&at).await?;
        let takes = |one: &Listed| one.has_issues != Some(false) && one.archived != Some(true);
        let container = |one: Listed| Container {
            id: one.full_name.clone(),
            key: Some(one.full_name.clone()),
            name: one.full_name,
        };
        Ok(found.into_iter().filter(takes).map(container).collect())
    }

    pub(super) async fn create(
        &self,
        container: &str,
        issue: &NewIssue,
    ) -> Result<Issue, ConnectorFailed> {
        let Named { owner, name } = Named::repository(container)?;
        let with = issue.fields.as_ref();
        let people = with.and_then(|with| with.assignee.as_ref()?.as_ref());
        let people = people
            .map(|people| people.add.as_slice())
            .unwrap_or_default();
        let people: Vec<&str> = people.iter().map(|person| person.id.as_str()).collect();
        let milestone = with.and_then(|with| with.milestone.as_ref()?.as_ref());
        let kind = with.and_then(|with| with.kind.as_ref());
        // GitHub sets labels, people and a milestone only for someone who can push, and drops them silently for anyone else;
        // it makes the labels the repository lacks.
        let body = fields([
            ("title", Some(json!(issue.title))),
            ("body", Some(json!(issue.body))),
            (
                "labels",
                (!issue.labels.is_empty()).then(|| json!(issue.labels)),
            ),
            ("assignees", (!people.is_empty()).then(|| json!(people))),
            ("milestone", milestone.map(|one| as_number(&one.id))),
            ("type", kind.map(|kind| json!(kind.name))),
        ]);
        let at = format!("{}/issues", self.repo(&[owner, name]));
        let filed: IssueAnswer = self.http.json("POST", &at, Some(&body)).await?;
        Ok(filed.issue(owner, name))
    }

    pub(super) async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let (Named { owner, name }, _) = parsed(&issue.reference)?;
        self.choices_of(owner, name, field).await
    }

    pub(super) async fn choices_in(
        &self,
        container: &str,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let Named { owner, name } = Named::repository(container)?;
        self.choices_of(owner, name, field).await
    }

    /// What a field of an issue in a repository can be set to: the same for one filed there already as for one about to be.
    async fn choices_of(
        &self,
        owner: &str,
        name: &str,
        field: ChosenField,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let at = self.repo(&[owner, name]);
        match field {
            ChosenField::Status => Ok(issue_states()),
            ChosenField::Labels => {
                let at = format!("{at}/labels?per_page=100&page=");
                let labels: Vec<NameAnswer> = self.pages(&at).await?;
                let labels = labels.into_iter();
                Ok(labels
                    .map(|label| choice(label.name.clone(), label.name))
                    .collect())
            }
            // Those GitHub lets it be assigned to: the repository's people.
            ChosenField::Assignee => {
                let at = format!("{at}/assignees?per_page=100&page=");
                let people: Vec<User> = self.pages(&at).await?;
                let person = |user: User| Choice {
                    also: Some(vec![user.login.clone()]),
                    name: user.name.flatten().unwrap_or_else(|| user.login.clone()),
                    id: user.login,
                    within: None,
                };
                Ok(people.into_iter().map(person).collect())
            }
            // A milestone, still open, is where GitHub groups an issue's work.
            ChosenField::Milestone => {
                let at = format!("{at}/milestones?state=open&per_page=100&page=");
                let milestones: Vec<OpenMilestone> = self.pages(&at).await?;
                let milestones = milestones.into_iter();
                Ok(milestones
                    .map(|one| choice(one.number.to_string(), one.title))
                    .collect())
            }
            // The owner's boards still open: a repository's issue goes on any of its owner's.
            ChosenField::Project => {
                let boards = self.boards(owner).await?.into_iter();
                let open = boards.filter(|board| !board.closed);
                Ok(open.map(|board| choice(board.id, board.title)).collect())
            }
            ChosenField::Type => self.types_of(owner).await,
            ChosenField::Cycle => Err(Self::no_choice(IssueField::Cycle)),
            ChosenField::Components => Err(Self::no_choice(IssueField::Components)),
        }
    }

    fn no_choice(field: IssueField) -> ConnectorFailed {
        cant_change(PRODUCT, field, no_field(field).unwrap_or_default())
    }

    /// An organisation's types, those turned on; a user has none, and GitHub says it has no such organisation.
    async fn types_of(&self, owner: &str) -> Result<Vec<Choice>, ConnectorFailed> {
        let at = format!("{}/orgs/{}/issue-types", self.api, encode_component(owner));
        let types = self.http.get::<Vec<IssueType>>(&at).await;
        let types = types.map_err(|refused| match refused.reason {
            Reason::NotFound => {
                let why = format!(
                    "GitHub’s issue types are an organisation’s, and {owner} isn’t one: its repositories’ issues have none"
                );
                cant_change(PRODUCT, IssueField::Type, &why)
            }
            _ => refused,
        })?;
        let on = types
            .into_iter()
            .filter(|kind| kind.is_enabled != Some(false));
        Ok(on
            .map(|kind| choice(kind.name.clone(), kind.name))
            .collect())
    }

    /// Who an assignee is in a repository, by login: the one of its people whose login or name it is; none where none is.
    pub(super) async fn assignee_in(
        &self,
        owner: &str,
        name: &str,
        typed: &str,
    ) -> Result<Option<String>, ConnectorFailed> {
        let people = self.choices_of(owner, name, ChosenField::Assignee).await?;
        let mut people = people.into_iter();
        let found = people.find(|person| same(&person.id, typed) || same(&person.name, typed));
        Ok(found.map(|person| person.id))
    }

    /// The project boards of an owner.
    async fn boards(&self, owner: &str) -> Result<Vec<Board>, ConnectorFailed> {
        let named = json!({ "owner": owner });
        let answer: BoardsAnswer = self.http.graphql(&self.graphql, PROJECTS, named).await?;
        let boards = answer.owner.and_then(|owner| owner.boards);
        let boards = boards.map(|boards| boards.nodes).unwrap_or_default();
        Ok(boards.into_iter().flatten().collect())
    }

    /// The owner's project board of a name; none where it has none.
    pub(super) async fn board_named(
        &self,
        owner: &str,
        title: &str,
    ) -> Result<Option<Board>, ConnectorFailed> {
        let boards = self.boards(owner).await?;
        Ok(boards.into_iter().find(|board| same(&board.title, title)))
    }

    /// An issue's place on each project board it is on.
    pub(super) async fn board_items(
        &self,
        reference: &str,
    ) -> Result<Vec<BoardItem>, ConnectorFailed> {
        let (Named { owner, name }, number) = parsed(reference)?;
        let named = json!({ "owner": owner, "name": name, "number": number });
        let answer: ItemsAnswer = self
            .http
            .graphql(&self.graphql, PROJECT_ITEMS, named)
            .await?;
        let issue = answer.repository.and_then(|repository| repository.issue);
        let items = issue.map(|issue| issue.items.nodes).unwrap_or_default();
        Ok(items.into_iter().flatten().collect())
    }
}

/// `Number(id)`, as JSON has it: null for what is no number.
pub(super) fn as_number(id: &str) -> Value {
    number_in(id).map_or(Value::Null, |id| Num(id).value())
}
