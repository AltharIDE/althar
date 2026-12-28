//! GitLab's issues as a tracker's: read, listed, filed, changed and commented on, and what their fields can be set to.

use serde_json::{Value, json};

use super::answers::{IssueAnswer, NoteAnswer, User, said};
use super::{GITLAB_TRACKING, GitLab, PRODUCT, failed};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, as_number, fields, number_in};
use crate::model::{
    AddRemove, Choice, ChosenField, Container, Issue, IssueChange, IssueComment, IssueField,
    IssueQuery, IssueState, Mine, Named, NewIssue, NewLink, Started, Status, StatusCategory,
    TrackerCapabilities, alike, cant_change,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many of the account's issues are listed where it isn't said.
const MINE: usize = 50;

/// What GitLab sets as it files an issue, beside its title, body and labels; the rest Althar sets right after.
pub(super) const ISSUE_CREATES: [IssueField; 5] = [
    IssueField::Assignee,
    IssueField::Milestone,
    IssueField::Estimate,
    IssueField::Type,
    IssueField::Due,
];

shape! {
    struct LabelAnswer { name: String }

    struct OpenMilestone { id: Num, title: String }

    /// A project the account is on, and whether issues can be filed there.
    struct Listed {
        path_with_namespace: String,
        issues_enabled?: bool,
    }
}

althar_kit::js::patterns! {
    /// `group/sub/project#12`: the ref GitLab's issues go by.
    ISSUE_REF = new(r"^(.+/[^/#\s]+)#(\d+)$");
    /// `group/sub/project`: a project, where an issue is filed.
    PROJECT_REF = new(r"^[^/\s#]+(?:/[^/\s#]+)+$");
}

/// Something a field of an issue can be set to on every GitLab.
pub(super) struct Fixed {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    /// Other words it answers to.
    pub(super) also: &'static [&'static str],
}

/// An issue's statuses on GitLab: open or closed, by the event that takes it there.
pub(super) const ISSUE_STATES: [Fixed; 2] = [
    Fixed {
        id: "reopen",
        name: "Open",
        also: &["opened", "reopened"],
    },
    Fixed {
        id: "close",
        name: "Closed",
        also: &["done"],
    },
];

const fn kind(id: &'static str, name: &'static str) -> Fixed {
    Fixed {
        id,
        name,
        also: &[],
    }
}

/// GitLab's kinds of issue, by the name its API gives each; a test case is its Ultimate tier's.
const ISSUE_TYPES: [Fixed; 4] = [
    kind("issue", "Issue"),
    kind("incident", "Incident"),
    kind("test_case", "Test case"),
    kind("task", "Task"),
];

impl Fixed {
    fn choice(&self) -> Choice {
        let also = self.also.iter().map(|word| (*word).to_owned());
        let also: Vec<String> = also.collect();
        Choice {
            also: (!also.is_empty()).then_some(also),
            ..choice(self.id.to_owned(), self.name.to_owned())
        }
    }
}

fn choice(id: String, name: String) -> Choice {
    Choice {
        id,
        name,
        also: None,
        within: None,
    }
}

/// A ref's project, and its number in it; none for what is no GitLab issue's.
pub(super) fn issue_ref(reference: &str) -> Option<(&str, Num)> {
    let [_, path, number] = ISSUE_REF.exec::<3>(reference)?;
    Some((path?, Num(number_in(number?)?)))
}

/// The same, or the words for what isn't one.
fn parsed(reference: &str) -> Result<(&str, Num), ConnectorFailed> {
    let message = || format!("Not a GitLab issue: {reference}");
    issue_ref(reference).ok_or_else(|| failed(Reason::NotFound, message()))
}

/// A project by the path a container names it by, its groups then its own name: refused, without asking, where it can't be
/// one.
pub(super) fn project_in(container: &str) -> Result<&str, ConnectorFailed> {
    if PROJECT_REF.test(container) {
        return Ok(container);
    }
    let message = format!("Not a GitLab project: {container}");
    Err(failed(Reason::NotFound, message))
}

/// Why GitLab's issues don't change what they don't, in words an agent can pass on.
fn not_changed(field: IssueField) -> Option<&'static str> {
    Some(match field {
        IssueField::Priority => {
            "GitLab’s issues have no priority (a board’s priority is a label each project names)"
        }
        IssueField::Project => {
            "a GitLab issue’s project is where it lives: moving it to another is GitLab’s own Move, on the issue"
        }
        IssueField::Parent => {
            "GitLab’s epics are a group’s, on its paid tiers: Althar can’t set one yet"
        }
        IssueField::Cycle => {
            "GitLab’s iterations are a group’s, on its paid tiers: Althar can’t set one yet"
        }
        IssueField::Components => {
            "GitLab’s issues have no components: a label says what part of the project one is about"
        }
        _ => return None,
    })
}

/// GitLab's refusal of a field it doesn't change, in its own words where it has them.
fn refusal(field: IssueField, otherwise: &str) -> ConnectorFailed {
    cant_change(PRODUCT, field, not_changed(field).unwrap_or(otherwise))
}

/// Who an issue is assigned to after a change, by GitLab's ids: those added first, then those it had, less those taken off.
/// GitLab's free tier keeps only the first, so there the one added takes it, as on a tracker of one.
fn assignees_after(had: &[User], change: &AddRemove) -> Vec<Value> {
    let ids = |people: &[Choice]| -> Vec<Value> {
        people.iter().map(|person| as_number(&person.id)).collect()
    };
    let off = ids(&change.remove);
    let mut after: Vec<Value> = Vec::new();
    let had = had.iter().map(|user| user.id.value());
    for id in ids(&change.add).into_iter().chain(had) {
        if !after.contains(&id) && !off.contains(&id) {
            after.push(id);
        }
    }
    after
}

/// Labels as GitLab takes them, by name; none where there are none.
fn labelled(labels: Option<&[Choice]>) -> Option<Value> {
    let labels = labels.filter(|labels| !labels.is_empty())?;
    let names: Vec<&str> = labels.iter().map(|label| label.name.as_str()).collect();
    Some(json!(names.join(",")))
}

/// What of an issue GitLab is asked to change, with who it is assigned to after. Labels are added and taken off by name; 0
/// takes the assignees or the milestone off, and null a weight or a due day.
fn edit_of(wanted: &IssueChange, assignees: Option<Vec<Value>>) -> Value {
    let status = wanted.status.as_ref().map(|status| status.id.as_str());
    let event = status.or(wanted.close.then_some("close"));
    let assignees = assignees.map(|ids| {
        if ids.is_empty() {
            json!([0])
        } else {
            json!(ids)
        }
    });
    let milestone = wanted.milestone.as_ref().map(|milestone| {
        let milestone = milestone.as_ref();
        milestone.map_or(json!(0), |milestone| as_number(&milestone.id))
    });
    let labels = wanted.labels.as_ref();
    fields([
        ("title", wanted.title.as_ref().map(|title| json!(title))),
        (
            "description",
            wanted.description.as_ref().map(|text| json!(text)),
        ),
        ("state_event", event.map(|event| json!(event))),
        ("assignee_ids", assignees),
        ("milestone_id", milestone),
        ("weight", wanted.estimate.map(|weight| json!(weight))),
        (
            "issue_type",
            wanted.kind.as_ref().map(|kind| json!(kind.id)),
        ),
        ("due_date", wanted.due.as_ref().map(|due| json!(due))),
        ("add_labels", labelled(labels.map(|of| of.add.as_slice()))),
        (
            "remove_labels",
            labelled(labels.map(|of| of.remove.as_slice())),
        ),
    ])
}

impl IssueAnswer {
    /// It as Althar has an issue, in its project.
    pub(super) fn issue(&self, container: &str) -> Issue {
        let (status, category) = if self.state == "closed" {
            ("Closed", StatusCategory::Done)
        } else {
            ("Open", StatusCategory::Todo)
        };
        let milestone = self.milestone.iter().flatten().next();
        // A kind of issue by its plain name; one GitLab adds later by its own.
        let kind = said(&self.issue_type).map(|kind| {
            let known = ISSUE_TYPES.iter().find(|one| one.id == kind);
            known.map_or(kind, |known| known.name.to_owned())
        });
        let assignees = self.assignees.iter().flatten().flatten();
        Issue {
            id: self.id.to_string(),
            reference: format!("{container}#{}", self.iid),
            key: format!("#{}", self.iid),
            title: self.title.clone(),
            body: said(&self.description).unwrap_or_default(),
            url: self.web_url.clone(),
            status: Status {
                name: status.to_owned(),
                category,
            },
            priority: None,
            assignees: assignees.map(User::person).collect(),
            labels: self.labels.clone().unwrap_or_default(),
            container: Some(container.to_owned()),
            updated_at: self.updated_at.clone(),
            created_at: self.created_at.clone(),
            project: None,
            milestone: Some(milestone.map(|milestone| Named {
                id: milestone.id.to_string(),
                name: milestone.title.clone(),
            })),
            cycle: None,
            parent: None,
            kind: Some(kind),
            due: Some(said(&self.due_date)),
            estimate: Some(self.weight.flatten()),
            components: None,
        }
    }
}

impl GitLab {
    /// Where an issue is in the API, and its project, by its ref.
    fn issue_at<'a>(&self, reference: &'a str) -> Result<(String, &'a str), ConnectorFailed> {
        let (path, number) = parsed(reference)?;
        Ok((format!("{}/issues/{number}", self.project_at(path)), path))
    }

    pub(super) async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        let (at, path) = self.issue_at(reference)?;
        let answer: IssueAnswer = self.http.get(&at).await?;
        Ok(answer.issue(path))
    }

    pub(super) async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        let query = IssueQuery {
            container: which.container.clone(),
            mine: Some(true),
            ..IssueQuery::of(IssueState::Open, which.limit.unwrap_or(MINE))
        };
        Ok(self.find(&query).await?.issues)
    }

    /// An issue's latest comments, oldest first. Of the newest hundred notes: GitLab's own notes of what changed are among
    /// them, and are left out before the limit.
    pub(super) async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        let (at, _) = self.issue_at(&issue.reference)?;
        let at = format!("{at}/notes?sort=desc&order_by=created_at&per_page=100");
        let notes: Vec<NoteAnswer> = self.http.get(&at).await?;
        let said = notes.into_iter().filter(|note| !note.system).take(limit);
        let mut comments: Vec<IssueComment> = said
            .map(|note| IssueComment {
                author: Some(note.author.person()),
                body: note.body,
                at: note.created_at,
            })
            .collect();
        comments.reverse();
        Ok(comments)
    }

    pub(super) async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        let (at, _) = self.issue_at(&issue.reference)?;
        let body = json!({ "body": body });
        let at = format!("{at}/notes");
        self.http.json::<Value>("POST", &at, Some(&body)).await?;
        Ok(())
    }

    /// GitLab's issues link only to issues: the merge request's "Closes #12" links the two.
    pub(super) async fn link(
        &self,
        _issue: &Issue,
        _link: &NewLink,
    ) -> Result<(), ConnectorFailed> {
        Ok(())
    }

    /// An issue is open or closed: a board's In progress is a label each project names as it likes, so a started one is left
    /// as it is.
    pub(super) async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        Ok(Started::left_as_it_is(issue))
    }

    /// The projects the account is a member of, Guest or above (a Guest may open issues), not archived, with issues on; last
    /// active first.
    pub(super) async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        let at = format!(
            "{}/projects?membership=true&min_access_level=10&archived=false&with_issues_enabled=true&order_by=last_activity_at&per_page=100&simple=true&page=",
            self.api
        );
        let found: Vec<Listed> = self.pages(&at).await?;
        let takes = |one: &Listed| one.issues_enabled != Some(false);
        let container = |one: Listed| Container {
            id: one.path_with_namespace.clone(),
            key: Some(one.path_with_namespace.clone()),
            name: one.path_with_namespace,
        };
        Ok(found.into_iter().filter(takes).map(container).collect())
    }

    pub(super) async fn create(
        &self,
        container: &str,
        issue: &NewIssue,
    ) -> Result<Issue, ConnectorFailed> {
        let path = project_in(container)?;
        let with = issue.fields.clone().unwrap_or_default();
        let creates = TrackerCapabilities {
            changes: ISSUE_CREATES.to_vec(),
            ..GITLAB_TRACKING.clone()
        };
        if let Some(field) = creates.unchangeable(&with) {
            let why = "GitLab files an issue without it: Althar sets it once the issue is filed";
            return Err(refusal(field, why));
        }
        // A new issue has no one on it to keep: those added are all it has.
        let people = with.assignee.as_ref().and_then(Option::as_ref);
        let people = people.map(|people| assignees_after(&[], people));
        let people = people.filter(|people| !people.is_empty());
        let milestone = with.milestone.as_ref().and_then(Option::as_ref);
        let labels = (!issue.labels.is_empty()).then(|| json!(issue.labels.join(",")));
        // GitLab makes a project label for any it lacks, so every label is sent as it is.
        let body = fields([
            ("title", Some(json!(issue.title))),
            ("description", Some(json!(issue.body))),
            ("labels", labels),
            ("assignee_ids", people.map(|people| json!(people))),
            ("milestone_id", milestone.map(|one| as_number(&one.id))),
            ("weight", with.estimate.flatten().map(|of| json!(of))),
            ("issue_type", with.kind.as_ref().map(|kind| json!(kind.id))),
            ("due_date", with.due.flatten().map(|due| json!(due))),
        ]);
        let at = format!("{}/issues", self.project_at(path));
        let filed: IssueAnswer = self.http.json("POST", &at, Some(&body)).await?;
        Ok(filed.issue(container))
    }

    pub(super) async fn update(
        &self,
        issue: &Issue,
        wanted: &IssueChange,
    ) -> Result<Issue, ConnectorFailed> {
        if let Some(field) = GITLAB_TRACKING.unchangeable(wanted) {
            return Err(refusal(field, "GitLab’s issues haven’t one"));
        }
        let (at, path) = self.issue_at(&issue.reference)?;
        // GitLab takes the whole list: worked out from who is on it now, not as Althar last read it, so no one else is taken
        // off.
        let assignees = match &wanted.assignee {
            None => None,
            Some(None) => Some(Vec::new()),
            Some(Some(change)) => {
                let now: IssueAnswer = self.http.get(&at).await?;
                let had = now.assignees.flatten().unwrap_or_default();
                Some(assignees_after(&had, change))
            }
        };
        let edit = edit_of(wanted, assignees);
        let answer: IssueAnswer = if edit.as_object().is_some_and(|edit| edit.is_empty()) {
            self.http.get(&at).await?
        } else {
            self.http.json("PUT", &at, Some(&edit)).await?
        };
        Ok(answer.issue(path))
    }

    pub(super) async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let (path, _) = parsed(&issue.reference)?;
        self.choices_at(path, field, wanted).await
    }

    pub(super) async fn choices_in(
        &self,
        container: &str,
        field: ChosenField,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        self.choices_at(project_in(container)?, field, wanted).await
    }

    /// What a field of an issue in a project can be set to, by the project's path: the same for one filed there as for one
    /// still to be.
    async fn choices_at(
        &self,
        path: &str,
        field: ChosenField,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let at = self.project_at(path);
        let otherwise = "GitLab’s issues haven’t one";
        match field {
            ChosenField::Status => Ok(ISSUE_STATES.iter().map(Fixed::choice).collect()),
            ChosenField::Type => Ok(ISSUE_TYPES.iter().map(Fixed::choice).collect()),
            ChosenField::Labels => {
                let at = format!("{at}/labels?per_page=100&page=");
                let labels: Vec<LabelAnswer> = self.pages(&at).await?;
                let labels = labels.into_iter();
                Ok(labels
                    .map(|label| choice(label.name.clone(), label.name))
                    .collect())
            }
            // The project's people, its groups' included, found by a name where one is given.
            ChosenField::Assignee => {
                let wanted = wanted.map(althar_kit::js::trim).unwrap_or_default();
                let query = if wanted.is_empty() {
                    String::new()
                } else {
                    format!("query={}&", encode_component(wanted))
                };
                let at = format!("{at}/members/all?{query}per_page=100&page=");
                let people: Vec<User> = self.pages(&at).await?;
                let person = |user: User| Choice {
                    also: Some(vec![user.username.clone()]),
                    ..choice(
                        user.id.to_string(),
                        user.name.flatten().unwrap_or(user.username),
                    )
                };
                Ok(people.into_iter().map(person).collect())
            }
            // A milestone, still active, is where GitLab groups an issue's work.
            ChosenField::Milestone => {
                let at = format!("{at}/milestones?state=active&per_page=100&page=");
                let milestones: Vec<OpenMilestone> = self.pages(&at).await?;
                let milestones = milestones.into_iter();
                Ok(milestones
                    .map(|one| choice(one.id.to_string(), one.title))
                    .collect())
            }
            ChosenField::Project => Err(refusal(IssueField::Project, otherwise)),
            ChosenField::Cycle => Err(refusal(IssueField::Cycle, otherwise)),
            ChosenField::Components => Err(refusal(IssueField::Components, otherwise)),
        }
    }

    /// Who an assignee is in a project, by username: the one of its people whose username or name it is; none where none is.
    pub(super) async fn assignee_in(
        &self,
        path: &str,
        typed: &str,
    ) -> Result<Option<String>, ConnectorFailed> {
        let people = self.choices_at(path, ChosenField::Assignee, Some(typed));
        let login = |person: &Choice| person.also.as_ref().and_then(|also| also.first().cloned());
        let mut people = people.await?.into_iter();
        let found = people.find(|person| {
            login(person).is_some_and(|login| alike(&login, typed)) || alike(&person.name, typed)
        });
        Ok(found.as_ref().and_then(login))
    }
}
