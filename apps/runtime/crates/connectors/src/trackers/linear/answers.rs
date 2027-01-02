//! What Linear answers with, and the same as Althar has it.

use serde_json::Value;

use crate::http::Page;
use crate::json::{Fields, Num};
use crate::model::{
    Account, Issue, IssueComment, Named, ParentSaid, Person, Priority, PrioritySaid, Status,
    StatusCategory, Workspace,
};
use crate::shape::{Misread, Shape, needed, shape};

/// What of an issue is asked for.
pub(super) const ISSUE_FIELDS: &str = "
  fragment IssueFields on Issue {
    id identifier title description url priority priorityLabel updatedAt createdAt
    state { name type }
    assignee { id name displayName }
    labels { nodes { name } }
    team { key name }
    project { id name } projectMilestone { id name } cycle { number name } parent { identifier title } dueDate estimate
  }";

/// Who a token signs in as, and the workspace it reaches: its name, and the key its links carry.
pub(super) const VIEWER: &str = "viewer { id name displayName } organization { name urlKey }";

/// An answer's object of one field Althar asked for, by its name there.
macro_rules! holders {
    ($($(#[$about:meta])* $name:ident($field:literal);)*) => {
        $($(#[$about])*
        pub(super) struct $name<T>(pub(super) T);

        impl<T: Shape> Shape for $name<T> {
            fn named() -> String {
                Fields::named()
            }

            fn is(value: &Value) -> bool {
                value.is_object()
            }

            fn inside(value: &Value) -> Result<Self, Misread> {
                needed(&Fields::inside(value)?, $field).map(Self)
            }
        })*
    };
}

holders! {
    /// What is asked of an issue.
    OfIssue("issue");
    /// What is asked of a team.
    OfTeam("team");
    /// What is asked of whoever is signed in.
    OfViewer("viewer");
    /// One of a team's lists.
    Items("items");
    /// A team's states.
    States("states");
    /// An issue's comments.
    Comments("comments");
    /// The issues assigned to someone.
    Assigned("assignedIssues");
    /// A search's issues.
    Issues("issues");
    /// The teams.
    Teams("teams");
    /// Labels.
    Labels("issueLabels");
    /// What was filed.
    Created("issueCreate");
    /// What was changed.
    Updated("issueUpdate");
    /// What was said.
    Commented("commentCreate");
    /// What was linked.
    Linked("attachmentLinkURL");
    /// A list, read whole or to a bound.
    Nodes("nodes");
}

/// A page of a list, as Linear gives one: its nodes, and the cursor after them while there are more.
pub(super) struct Connection<T> {
    pub(super) nodes: Vec<T>,
    at: PageInfo,
}

impl<T: Shape> Shape for Connection<T> {
    fn named() -> String {
        Fields::named()
    }

    fn is(value: &Value) -> bool {
        value.is_object()
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let fields = Fields::inside(value)?;
        Ok(Self {
            nodes: needed(&fields, "nodes")?,
            at: needed(&fields, "pageInfo")?,
        })
    }
}

impl<T> Connection<T> {
    /// The cursor after it, while there are more.
    pub(super) fn next(&self) -> Option<String> {
        let more = self.at.more.then(|| self.at.end.clone().flatten());
        more.flatten()
    }
}

impl<T> From<Connection<T>> for Page<T, Option<String>> {
    fn from(page: Connection<T>) -> Self {
        Self {
            next: page.next().map(Some),
            items: page.nodes,
        }
    }
}

shape! {
    struct PageInfo {
        more("hasNextPage"): bool,
        end("endCursor")?: Option<String>,
    }

    pub(super) struct NamedAnswer { id: String, name: String }
    pub(super) struct LabelName { name: String }
    pub(super) struct LabelNames { nodes: Vec<LabelName> }
    pub(super) struct Standing { name: String, kind("type"): String }
    pub(super) struct InTeam { key: String, name: String }
    pub(super) struct InCycle { number: Num, name?: Option<String> }
    pub(super) struct Under { identifier: String, title: String }

    pub(super) struct UserAnswer {
        id: String,
        name: String,
        display("displayName")?: String,
    }

    pub(super) struct IssueAnswer {
        id: String,
        identifier: String,
        title: String,
        description?: Option<String>,
        url: String,
        priority?: Option<Num>,
        priority_label("priorityLabel")?: Option<String>,
        updated_at("updatedAt"): String,
        created_at("createdAt")?: String,
        state?: Option<Standing>,
        assignee?: Option<UserAnswer>,
        labels?: LabelNames,
        team?: Option<InTeam>,
        project?: Option<NamedAnswer>,
        milestone("projectMilestone")?: Option<NamedAnswer>,
        cycle?: Option<InCycle>,
        parent?: Option<Under>,
        due("dueDate")?: Option<String>,
        estimate?: Option<Num>,
    }

    /// A comment as Linear gives one: its author is null where an integration wrote it.
    pub(super) struct CommentAnswer {
        body: String,
        created_at("createdAt"): String,
        user?: Option<UserAnswer>,
    }

    pub(super) struct Organization { name: String, key("urlKey"): String }

    pub(super) struct Viewer {
        viewer: UserAnswer,
        organization: Organization,
    }

    /// Whether Linear did it.
    pub(super) struct Done { success: bool }

    /// Whether Linear did it, and the issue after.
    pub(super) struct DoneTo {
        success: bool,
        issue?: Option<IssueAnswer>,
    }
}

/// A state's type, as every tracker's statuses fall into.
pub fn category_of(kind: &str) -> StatusCategory {
    match kind {
        "triage" => StatusCategory::Triage,
        "backlog" => StatusCategory::Backlog,
        "started" => StatusCategory::Started,
        "completed" => StatusCategory::Done,
        "canceled" => StatusCategory::Cancelled,
        _ => StatusCategory::Todo,
    }
}

/// The levels as Linear numbers them: 0 for none, 1 for urgent, down to 4 for low.
const PRIORITIES: [Priority; 5] = [
    Priority::None,
    Priority::Urgent,
    Priority::High,
    Priority::Medium,
    Priority::Low,
];

/// A level's number.
pub(super) fn priority_number(level: Priority) -> usize {
    let at = PRIORITIES.iter().position(|one| *one == level);
    at.unwrap_or_default()
}

/// The level of a number, none for one Linear hasn't.
fn level_of(number: Option<Num>) -> Priority {
    let number = number.unwrap_or_default();
    let mut levels = PRIORITIES.iter().enumerate();
    let level = levels.find(|(at, _)| Num::from(*at) == number);
    level.map_or(Priority::None, |(_, level)| *level)
}

impl NamedAnswer {
    fn named(&self) -> Named {
        Named {
            id: self.id.clone(),
            name: self.name.clone(),
        }
    }
}

impl UserAnswer {
    fn person(self) -> Person {
        Person {
            login: self.display.unwrap_or_else(|| self.name.clone()),
            name: Some(self.name),
            id: self.id,
            bot: false,
        }
    }
}

impl IssueAnswer {
    /// It as Althar has an issue.
    pub(super) fn issue(self) -> Issue {
        let level = level_of(self.priority.flatten());
        let unsaid = || match level {
            Priority::None => "No priority".to_owned(),
            level => level.as_str().to_owned(),
        };
        let status = self.state.flatten().map_or_else(
            || Status {
                name: "Todo".to_owned(),
                category: StatusCategory::Todo,
            },
            |state| Status {
                category: category_of(&state.kind),
                name: state.name,
            },
        );
        let labels = self.labels.map(|labels| labels.nodes).unwrap_or_default();
        let cycle = self.cycle.flatten().map(|cycle| cycle.called());
        let parent = self.parent.flatten();
        Issue {
            id: self.id,
            reference: self.identifier.clone(),
            key: self.identifier,
            title: self.title,
            body: self.description.flatten().unwrap_or_default(),
            url: self.url,
            status,
            priority: Some(PrioritySaid {
                level,
                name: self.priority_label.flatten().unwrap_or_else(unsaid),
            }),
            assignees: self
                .assignee
                .flatten()
                .map(UserAnswer::person)
                .into_iter()
                .collect(),
            labels: labels.into_iter().map(|label| label.name).collect(),
            container: self.team.flatten().map(|team| team.name),
            updated_at: self.updated_at,
            created_at: self.created_at,
            // Linear has no issue type or components: those are left absent, not none.
            project: Some(self.project.iter().flatten().next().map(NamedAnswer::named)),
            milestone: Some(
                self.milestone
                    .iter()
                    .flatten()
                    .next()
                    .map(NamedAnswer::named),
            ),
            cycle: Some(cycle),
            parent: Some(parent.map(|parent| ParentSaid {
                key: parent.identifier,
                title: parent.title,
            })),
            kind: None,
            due: Some(self.due.flatten()),
            estimate: Some(self.estimate.flatten()),
            components: None,
        }
    }
}

impl InCycle {
    /// Its name, or its number where it has none.
    fn called(self) -> String {
        let number = self.number;
        let numbered = || format!("Cycle {number}");
        self.name.flatten().unwrap_or_else(numbered)
    }
}

impl CommentAnswer {
    pub(super) fn comment(self) -> IssueComment {
        IssueComment {
            author: self.user.flatten().map(UserAnswer::person),
            body: self.body,
            at: self.created_at,
        }
    }
}

impl Viewer {
    pub(super) fn account(self) -> Account {
        let person = self.viewer.person();
        Account {
            id: person.id,
            login: person.login,
            name: person.name,
            workspace: Some(Workspace {
                key: self.organization.key,
                name: self.organization.name,
            }),
        }
    }
}
