//! What ClickUp answers with, and the same as Althar has it.

use althar_kit::js::trim;

use crate::dates::{day_in, iso};
use crate::json::{Num, number_in};
use crate::model::{
    Account, Issue, ParentSaid, Person, Priority, PrioritySaid, Status, StatusCategory,
};
use crate::shape::{Either, shape};

shape! {
    /// ClickUp's ids for people are numbers; Althar keeps them as strings.
    pub(super) struct User {
        id: Either<Num, String>,
        username?: Option<String>,
        email?: Option<String>,
    }

    /// A list's status, and its type.
    pub struct StatusAnswer { status: String, kind("type")?: Option<String> }

    pub(super) struct Named { name: String }
    pub(super) struct Level { priority?: Option<String> }
    pub(super) struct OnList { id: String, name?: Option<String> }

    pub(super) struct Task {
        id: String,
        custom_id?: Option<String>,
        name: String,
        markdown_description?: Option<String>,
        text_content?: Option<String>,
        status: StatusAnswer,
        date_created?: Option<String>,
        date_updated?: Option<String>,
        archived?: Option<bool>,
        assignees?: Option<Vec<User>>,
        tags?: Option<Vec<Named>>,
        priority?: Option<Level>,
        due_date?: Option<String>,
        url: String,
        list: OnList,
        team_id?: Option<String>,
        // The task it is a subtask of, by its id.
        parent?: Option<String>,
        // Its sprint points, where its space has them on.
        points?: Option<Num>,
        // Its task type, by the workspace's id for it; none (or 0) is ClickUp's own Task.
        custom_item_id?: Option<Num>,
    }

    pub(super) struct Workspace { id: String, name: String }
    pub(super) struct Workspaces { teams: Vec<Workspace> }

    pub(super) struct Id { id: String }
}

/// ClickUp's own type, which a task without one of the workspace's is.
pub(super) const DEFAULT_TYPE: &str = "Task";

/// A workspace's task types, by its ids for them, beside ClickUp's own.
pub(super) type Types = Vec<(Num, String)>;

/// A text ClickUp gave, where it gave one.
pub(super) fn said(text: &Option<Option<String>>) -> Option<&String> {
    text.iter().flatten().next()
}

althar_kit::js::patterns! {
    CANCELLED = new(r"\b(cancell?ed|won['’]?t do|dropped|rejected|abandoned)\b");
    BACKLOG = new(r"\b(backlog|icebox)\b");
    TODO = new(r"\b(to ?do|not started|open|new|ready)\b");
    TRIAGE = new(r"\b(triage)\b");
    /// Work under way now.
    NOW = any_case(r"\b(doing|in[ -]progress|working|started)\b");
}

/// A status's category, by its type and then its name. Open is to do (or the backlog, where its name says); done and closed are
/// done; a custom status is a step of the work under way, unless its name says otherwise. A name that says cancelled is
/// cancelled, whatever its type, since ClickUp has no type for it.
pub fn category_of(status: &StatusAnswer) -> StatusCategory {
    let name = status.status.to_lowercase();
    if CANCELLED.test(&name) {
        return StatusCategory::Cancelled;
    }
    let backlog = BACKLOG.test(&name);
    match status.kind() {
        Some("closed" | "done") => StatusCategory::Done,
        _ if backlog => StatusCategory::Backlog,
        Some("open") => StatusCategory::Todo,
        _ if TODO.test(&name) => StatusCategory::Todo,
        _ if TRIAGE.test(&name) => StatusCategory::Triage,
        _ => StatusCategory::Started,
    }
}

impl StatusAnswer {
    pub(super) fn kind(&self) -> Option<&str> {
        self.kind.as_ref()?.as_deref()
    }

    /// A status a task moves to as its work starts: a custom one named for work under way now, before one for review or what is
    /// blocked.
    pub(super) fn under_way(&self) -> bool {
        self.kind() == Some("custom") && NOW.test(&self.status)
    }

    pub(super) fn said(&self) -> Status {
        Status {
            name: self.status.clone(),
            category: category_of(self),
        }
    }
}

/// ClickUp's priorities, 1 to 4, by Althar's levels; none has none.
pub(super) fn priority_number(level: Priority) -> Option<u32> {
    match level {
        Priority::Urgent => Some(1),
        Priority::High => Some(2),
        Priority::Medium => Some(3),
        Priority::Low => Some(4),
        Priority::None => None,
    }
}

impl Level {
    fn said(&self) -> Option<PrioritySaid> {
        let (level, name) = match said(&self.priority)?.to_lowercase().as_str() {
            "urgent" => (Priority::Urgent, "Urgent"),
            "high" => (Priority::High, "High"),
            "normal" => (Priority::Medium, "Normal"),
            "low" => (Priority::Low, "Low"),
            _ => return None,
        };
        Some(PrioritySaid {
            level,
            name: name.to_owned(),
        })
    }
}

impl User {
    pub(super) fn id(&self) -> String {
        match &self.id {
            Either::A(id) => id.to_string(),
            Either::B(id) => id.clone(),
        }
    }

    /// What it goes by: its name, else its email, else its id.
    pub(super) fn login(&self) -> String {
        let known = said(&self.username).or_else(|| said(&self.email));
        known.cloned().unwrap_or_else(|| self.id())
    }

    pub(super) fn person(&self) -> Person {
        Person {
            id: self.id(),
            login: self.login(),
            name: said(&self.username).cloned(),
            bot: false,
        }
    }

    pub(super) fn account(&self) -> Account {
        Account {
            id: self.id(),
            login: self.login(),
            name: said(&self.username).cloned(),
            workspace: None,
        }
    }
}

/// A moment ClickUp says in milliseconds, as ISO 8601; none where it says none, or what no moment is.
pub(super) fn moment_of(ms: Option<&String>) -> Option<String> {
    let ms = ms.filter(|ms| !trim(ms).is_empty())?;
    iso(number_in(ms)? as i64)
}

/// The day a task is due, in UTC; none where it has none, or one past the year 9999, which no day is written as.
pub(super) fn day_of(due: Option<&String>) -> Option<String> {
    day_in(&moment_of(due)?)
}

/// What else is known of a task as it is read: its workspace's types by id, where they were read, and other tasks by id, for its
/// parent's key and title.
#[derive(Clone, Copy, Default)]
pub(super) struct Known<'a> {
    pub(super) types: Option<&'a Types>,
    pub(super) parents: &'a [(String, ParentSaid)],
}

impl Task {
    /// What it goes by: its custom id, where its workspace gives them.
    pub(super) fn key(&self) -> &String {
        said(&self.custom_id).unwrap_or(&self.id)
    }

    /// It as the parent of another.
    pub(super) fn as_parent(&self) -> ParentSaid {
        ParentSaid {
            key: self.key().clone(),
            title: self.name.clone(),
        }
    }

    /// Its type, where its workspace's were read; none where that isn't known.
    fn kind(&self, types: Option<&Types>) -> Option<String> {
        // A workspace's task list doesn't say a task's type, so one read there has none to tell.
        match (types?, self.custom_item_id?) {
            (_, None | Some(Num(0.0))) => Some(DEFAULT_TYPE.to_owned()),
            (types, Some(id)) => {
                let known = types.iter().rev().find(|(known, _)| *known == id);
                known.map(|(_, name)| name.clone())
            }
        }
    }

    /// A task. Its type is said where its workspace's types were read; its parent where the parent was read too; its estimate
    /// (sprint points) where its space has them. What wasn't read is left out, not said to be none.
    pub(super) fn issue(&self, known: Known<'_>) -> Issue {
        let parent = self.parent.as_ref().and_then(|parent| match parent {
            None => Some(None),
            Some(id) => {
                let parent = known.parents.iter().rev().find(|(known, _)| known == id);
                parent.map(|(_, parent)| Some(parent.clone()))
            }
        });
        Issue {
            estimate: self.points,
            kind: self.kind(known.types).map(Some),
            parent,
            ..self.plainly()
        }
    }

    /// It with nothing said of what else it takes reading to know.
    pub(super) fn plainly(&self) -> Issue {
        let created_at = moment_of(said(&self.date_created));
        let body = said(&self.markdown_description).or_else(|| said(&self.text_content));
        let level = self.priority.iter().flatten().next();
        let updated_at = moment_of(said(&self.date_updated)).or_else(|| created_at.clone());
        Issue {
            id: self.id.clone(),
            reference: self.id.clone(),
            key: self.key().clone(),
            title: self.name.clone(),
            body: body.cloned().unwrap_or_default(),
            url: self.url.clone(),
            status: self.status.said(),
            priority: level.and_then(Level::said),
            assignees: (self.assignees.iter().flatten().flatten())
                .map(User::person)
                .collect(),
            labels: (self.tags.iter().flatten().flatten())
                .map(|tag| tag.name.clone())
                .collect(),
            container: said(&self.list.name).cloned(),
            updated_at: updated_at.unwrap_or_else(|| "1970-01-01T00:00:00.000Z".to_owned()),
            created_at,
            project: None,
            milestone: None,
            cycle: None,
            parent: None,
            kind: None,
            due: Some(day_of(said(&self.due_date))),
            estimate: None,
            components: None,
        }
    }
}
