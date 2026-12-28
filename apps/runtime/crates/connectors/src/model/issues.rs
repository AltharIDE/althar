//! An issue on a tracker, what of it can change, and one to file.

use serde::{Deserialize, Serialize};

use super::kinds::{Person, words};
use crate::json::{Num, said};

words! {
    /// Where an issue stands, as a category every tracker's statuses fall into.
    StatusCategory {
        /// Not looked at yet.
        Triage = "triage",
        /// For later.
        Backlog = "backlog",
        /// To do.
        Todo = "todo",
        /// Under way.
        Started = "started",
        /// Done.
        Done = "done",
        /// Won't be done.
        Cancelled = "cancelled",
    }

    /// How pressing an issue is.
    Priority {
        /// Before all else.
        Urgent = "urgent",
        /// High.
        High = "high",
        /// Medium.
        Medium = "medium",
        /// Low.
        Low = "low",
        /// Not said.
        None = "none",
    }

    /// What of an issue Althar can change, where the tracker can.
    IssueField {
        /// Any of the tracker's own.
        Status = "status",
        /// Closing it.
        Close = "close",
        /// Its priority.
        Priority = "priority",
        /// Who it is assigned to.
        Assignee = "assignee",
        /// Its labels.
        Labels = "labels",
        /// Linear's project, a GitHub project board.
        Project = "project",
        /// Linear's project milestone, GitHub's and GitLab's milestone, Jira's fix version.
        Milestone = "milestone",
        /// Linear's.
        Cycle = "cycle",
        /// The issue it is part of.
        Parent = "parent",
        /// Linear's points, GitLab's weight.
        Estimate = "estimate",
        /// Jira's issue type, GitHub's issue type, GitLab's.
        Type = "type",
        /// Jira's.
        Components = "components",
        /// When it is due.
        Due = "due",
        /// Its title.
        Title = "title",
        /// Its description.
        Description = "description",
    }

    /// The fields set to one of the tracker's own, which `Tracker::choices` and `Tracker::choices_in` list.
    ChosenField {
        /// Its status.
        Status = "status",
        /// Its labels.
        Labels = "labels",
        /// Who it is assigned to.
        Assignee = "assignee",
        /// The project it is in.
        Project = "project",
        /// Its milestone.
        Milestone = "milestone",
        /// Its cycle.
        Cycle = "cycle",
        /// Its kind.
        Type = "type",
        /// The components it is in.
        Components = "components",
    }
}

/// An issue's status, in the tracker's words and as a category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The tracker's own name for it.
    pub name: String,
    /// What it comes to.
    pub category: StatusCategory,
}

/// An issue's priority, as a level and in the tracker's words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrioritySaid {
    /// What it comes to.
    pub level: Priority,
    /// The tracker's own name for it.
    pub name: String,
}

/// Something of the tracker's, by its id and name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    /// The tracker's own id.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// The issue another is part of, as it says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentSaid {
    /// Its key.
    pub key: String,
    /// Its title.
    pub title: String,
}

/// An issue, card or work item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    /// The tracker's own id.
    pub id: String,
    /// What `Tracker::issue` takes to read it again: the key, or `owner/repo#12` for a code host's issue.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The tracker's key, as it shows it: MER-231, PROJ-123, `#12`.
    pub key: String,
    /// Its title.
    pub title: String,
    /// Its description, in Markdown.
    pub body: String,
    /// Its page.
    pub url: String,
    /// Where it stands.
    pub status: Status,
    /// How pressing it is.
    pub priority: Option<PrioritySaid>,
    /// Who it is assigned to.
    pub assignees: Vec<Person>,
    /// Its labels, by name.
    pub labels: Vec<String>,
    /// Where it lives, by the tracker's name for it: a team, a project, a board, a repository.
    pub container: Option<String>,
    /// When it last changed.
    pub updated_at: String,
    /// When it was made, as an ISO time; absent where the tracker doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    // What else it is in or has, where the tracker has the field and says it as it reads one: null where it has none; absent
    // where the tracker hasn't the field, or Althar doesn't read it there.
    /// The project it is in, besides where it lives: Linear's project.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub project: Option<Option<Named>>,
    /// Its milestone: Linear's project milestone, GitHub's and GitLab's milestone, Jira's fix version.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub milestone: Option<Option<Named>>,
    /// Linear's cycle it is in.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub cycle: Option<Option<String>>,
    /// The issue it is part of: Linear's parent, Jira's parent or epic. Not read on GitHub, whose issue says nothing of its
    /// parent; Althar sets one there, but can't say it is so already.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub parent: Option<Option<ParentSaid>>,
    /// Its kind: Jira's issue type, GitHub's issue type, GitLab's (issue, incident, task).
    #[serde(
        rename = "type",
        default,
        with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub kind: Option<Option<String>>,
    /// When it is due, as a day (2026-11-30).
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub due: Option<Option<String>>,
    /// Its estimate: Linear's points, GitLab's weight.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Option<Num>>,
    /// Jira's components it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<Vec<String>>,
}

/// A comment on an issue: who wrote it, what it says, in Markdown, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueComment {
    /// Who wrote it.
    pub author: Option<Person>,
    /// Its words.
    pub body: String,
    /// When.
    pub at: String,
}

/// Where an issue can be filed, by the tracker's name for it: a Linear team, a Jira project, a list on a Trello board, a
/// repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    /// What `Tracker::create` takes: the tracker's own id for it.
    pub id: String,
    /// A short name a person may type for it, where the tracker has one: a team's or a project's key (MER, PAY), a
    /// repository's path.
    pub key: Option<String>,
    /// Its name, as the tracker shows it: Meridian, Payments, `Roadmap / To do`, `acme/api`.
    pub name: String,
}

/// An issue to file: its title, its body in Markdown, the labels to put on it, and its priority, where the tracker has
/// priorities. What else it is filed with is `fields`, by the tracker's own ids as `Tracker::choices_in` gave them: only
/// fields in `capabilities.creates`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewIssue {
    /// Its title.
    pub title: String,
    /// Its description, in Markdown.
    pub body: String,
    /// Its labels, by name.
    pub labels: Vec<String>,
    /// Its priority; left out, or on a tracker without them, it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<IssueChange>,
}

/// Something a field can be set to, as the tracker lists it: its own id, its name, and other words it answers to (a login, an
/// email, `current` for Linear's cycle under way).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// The tracker's own id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Other words it answers to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<Vec<String>>,
    /// The id of the choice it sits within, where it does: a Linear milestone's project.
    #[serde(rename = "in", default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

impl Choice {
    /// One that answers to its name alone.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            also: None,
            within: None,
        }
    }
}

/// An issue another is part of, as `Tracker::issue` read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentIssue {
    /// Its id.
    pub id: String,
    /// Its ref.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Its key.
    pub key: String,
}

/// Those put on an issue and those taken off: the others stay.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddRemove {
    /// Put on.
    pub add: Vec<Choice>,
    /// Taken off.
    pub remove: Vec<Choice>,
}

/// A change to an issue, by the tracker's own ids as `Tracker::choices` gave them: each field left out stays as it is. Null
/// takes every assignee off, or a project, milestone, cycle, parent, estimate or due day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IssueChange {
    /// Its status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Choice>,
    /// Closes it as done, by the tracker's own way (Linear's and Jira's done status, GitHub's and GitLab's closed, Trello's
    /// archive).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub close: bool,
    /// Its priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// Who it is assigned to; where an issue has one assignee (`capabilities.assignees` is `one`), the one added is in
    /// place of whoever had it.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub assignee: Option<Option<AddRemove>>,
    /// Its labels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<AddRemove>,
    /// The project it is in.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub project: Option<Option<Choice>>,
    /// Its milestone.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub milestone: Option<Option<Choice>>,
    /// Its cycle.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub cycle: Option<Option<Choice>>,
    /// The issue it is part of.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub parent: Option<Option<ParentIssue>>,
    /// Its estimate.
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Option<Num>>,
    /// Its kind.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Choice>,
    /// The components it is in after, in place of those it had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<Vec<Choice>>,
    /// The day it is due (2026-11-30).
    #[serde(default, with = "said", skip_serializing_if = "Option::is_none")]
    pub due: Option<Option<String>>,
    /// Its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Its description, in Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl IssueChange {
    /// Whether it touches a field.
    pub fn has(&self, field: IssueField) -> bool {
        match field {
            IssueField::Status => self.status.is_some(),
            IssueField::Close => self.close,
            IssueField::Priority => self.priority.is_some(),
            IssueField::Assignee => self.assignee.is_some(),
            IssueField::Labels => self.labels.is_some(),
            IssueField::Project => self.project.is_some(),
            IssueField::Milestone => self.milestone.is_some(),
            IssueField::Cycle => self.cycle.is_some(),
            IssueField::Parent => self.parent.is_some(),
            IssueField::Estimate => self.estimate.is_some(),
            IssueField::Type => self.kind.is_some(),
            IssueField::Components => self.components.is_some(),
            IssueField::Due => self.due.is_some(),
            IssueField::Title => self.title.is_some(),
            IssueField::Description => self.description.is_some(),
        }
    }

    /// The fields it touches, in the model's order.
    pub fn fields(&self) -> Vec<IssueField> {
        let touched = |field: &IssueField| self.has(*field);
        IssueField::ALL.iter().copied().filter(touched).collect()
    }

    /// The same without the fields `leave` says to leave out.
    fn without(mut self, leave: impl Fn(IssueField) -> bool) -> Self {
        for field in self.fields() {
            if !leave(field) {
                continue;
            }
            match field {
                IssueField::Status => self.status = None,
                IssueField::Close => self.close = false,
                IssueField::Priority => self.priority = None,
                IssueField::Assignee => self.assignee = None,
                IssueField::Labels => self.labels = None,
                IssueField::Project => self.project = None,
                IssueField::Milestone => self.milestone = None,
                IssueField::Cycle => self.cycle = None,
                IssueField::Parent => self.parent = None,
                IssueField::Estimate => self.estimate = None,
                IssueField::Type => self.kind = None,
                IssueField::Components => self.components = None,
                IssueField::Due => self.due = None,
                IssueField::Title => self.title = None,
                IssueField::Description => self.description = None,
            }
        }
        self
    }

    /// What of it `create` takes, and what is left for `update` right after: by the fields a tracker sets as it files.
    pub fn split_for_create(self, creates: &[IssueField]) -> (Self, Self) {
        let after = self.clone().without(|field| creates.contains(&field));
        (self.without(|field| !creates.contains(&field)), after)
    }
}

/// The one person a change puts on an issue that has one assignee: the last added; none where it takes them off.
pub fn one_assignee(change: Option<&AddRemove>) -> Option<&Choice> {
    change?.add.last()
}

/// What `Tracker::start` did: moved the issue, or left it as it was; and the status it is in now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    /// Whether it moved.
    pub moved: bool,
    /// Where it stands now.
    pub status: Status,
}

impl Started {
    /// An issue left as it is, by a tracker that has no "in progress" to move it to, or as it is past one.
    pub fn left_as_it_is(issue: &Issue) -> Self {
        Self {
            moved: false,
            status: issue.status.clone(),
        }
    }
}

/// Whether an issue's work hasn't started: what `Tracker::start` may move on, and nothing else.
pub fn unstarted(category: StatusCategory) -> bool {
    use StatusCategory::{Backlog, Todo, Triage};
    matches!(category, Triage | Backlog | Todo)
}
