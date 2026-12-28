//! ClickUp's tasks as they are changed, and moved on as Althar's own task starts.

use serde_json::{Value, json};

use super::answers::{StatusAnswer, category_of, day_of, priority_number};
use super::choices::type_id;
use super::lists::ListAnswer;
use super::{ClickUp, PRODUCT, failed, named, numbered, unchanged};
use crate::dates::date_parse;
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, fields};
use crate::model::{
    Choice, Issue, IssueChange, IssueField, ParentIssue, Started, StatusCategory, cant_change,
    unstarted,
};
use crate::products::escapes::encode_component;

althar_kit::js::patterns! {
    DAY = new(r"^\d{4}-\d{2}-\d{2}$");
}

/// A day as ClickUp takes a due date: noon UTC, in milliseconds.
pub(super) fn due_at(day: &str) -> Result<i64, ConnectorFailed> {
    let at = date_parse(&format!("{day}T12:00:00.000Z")).filter(|_| DAY.test(day));
    let at = at.filter(|at| day_of(Some(&at.to_string())).as_deref() == Some(day));
    at.ok_or_else(|| failed(Reason::Rejected, format!("Not a day: {day}")))
}

/// People as ClickUp takes them, by their numbers.
pub(super) fn people<'a>(
    ids: impl Iterator<Item = &'a String>,
) -> Result<Vec<Num>, ConnectorFailed> {
    ids.map(|id| numbered(id, "member")).collect()
}

fn ids_of(choices: &[Choice]) -> impl Iterator<Item = &String> {
    choices.iter().map(|choice| &choice.id)
}

/// A parent as ClickUp takes it, by its id: never the task itself.
fn parent_id<'a>(task: &str, parent: &'a ParentIssue) -> Result<&'a str, ConnectorFailed> {
    let id = named(&parent.id, "task")?;
    if id == task {
        return Err(failed(Reason::Rejected, "A task can’t be its own subtask"));
    }
    Ok(id)
}

/// The status a task closes into: its list's closed one, else its last done one.
fn closing(list: &ListAnswer) -> Result<String, ConnectorFailed> {
    let statuses = list.statuses();
    let closed = statuses.iter().find(|one| one.kind() == Some("closed"));
    let done = || statuses.iter().rfind(|one| one.kind() == Some("done"));
    let into = closed.or_else(done).map(|status| status.status.clone());
    into.ok_or_else(|| {
        let message = "Its list has no closed or done status";
        failed(Reason::Rejected, message)
    })
}

impl ClickUp {
    /// Sets a task's sprint points, on their own, so a refusal says what it was about: a value off the workspace's scale, or a
    /// space with them off.
    async fn set_points(&self, at: &str, points: Option<Num>) -> Result<(), ConnectorFailed> {
        let edit = json!({ "points": points });
        let set = self.call::<Value>("PUT", at, Some(&edit)).await;
        let points = points.map_or("null".to_owned(), |points| points.to_string());
        set.map(drop).map_err(|refused| {
            if refused.reason != Reason::Rejected {
                return refused;
            }
            let why = refused.message;
            let message = format!(
                "ClickUp didn’t take {points} sprint points ({why}): its workspace’s Sprint Points scale may not have it, or its space has Sprint Points off"
            );
            ConnectorFailed {
                status: refused.status,
                ..failed(Reason::Rejected, message)
            }
        })
    }

    pub(super) async fn update(
        &self,
        issue: &Issue,
        wanted: &IssueChange,
    ) -> Result<Issue, ConnectorFailed> {
        if let Some(refused) = wanted.fields().into_iter().find_map(unchanged) {
            return Err(refused);
        }
        let task = named(&issue.id, "task")?;
        let (add, rem) = match &wanted.assignee {
            None => (Vec::new(), Vec::new()),
            Some(None) => {
                let all = issue.assignees.iter().map(|person| &person.id);
                (Vec::new(), people(all)?)
            }
            Some(Some(change)) => (
                people(ids_of(&change.add))?,
                people(ids_of(&change.remove))?,
            ),
        };
        // ClickUp's docs say a subtask can't be made a task again by taking its parent off.
        if wanted.parent == Some(None) {
            let why = "ClickUp can’t turn a subtask back into a task of its own";
            return Err(cant_change(PRODUCT, IssueField::Parent, why));
        }
        let due = match &wanted.due {
            None => None,
            Some(None) => Some(Value::Null),
            Some(Some(day)) => Some(json!(due_at(day)?)),
        };
        let status = if wanted.close {
            Some(closing(&self.list_of_task(issue).await?)?)
        } else {
            wanted.status.as_ref().map(|status| status.id.clone())
        };
        let parent = wanted.parent.iter().flatten().next();
        let parent = parent.map(|parent| parent_id(task, parent)).transpose()?;
        let kind = wanted.kind.as_ref().map(type_id).transpose()?;
        // Its name, description, status, priority, due day, people, parent and type, in one edit; its points in their own, below.
        let moved = !(add.is_empty() && rem.is_empty());
        let edit = fields([
            ("name", wanted.title.as_ref().map(|title| json!(title))),
            (
                "markdown_content",
                wanted.description.as_ref().map(|text| json!(text)),
            ),
            ("status", status.map(|status| json!(status))),
            (
                "priority",
                wanted.priority.map(|level| json!(priority_number(level))),
            ),
            ("due_date", due.clone()),
            ("due_date_time", due.map(|_| json!(false))),
            (
                "assignees",
                moved.then(|| json!({ "add": add, "rem": rem })),
            ),
            ("parent", parent.map(|parent| json!(parent))),
            ("custom_item_id", kind.map(|kind| json!(kind))),
        ]);
        let at = format!("/task/{task}");
        if edit.as_object().is_some_and(|edit| !edit.is_empty()) {
            self.call::<Value>("PUT", &at, Some(&edit)).await?;
        }
        if let Some(points) = wanted.estimate {
            self.set_points(&at, points).await?;
        }
        // A tag is added and taken off by its name, leaving the others.
        let has = |label: &Choice| {
            let name = label.name.to_lowercase();
            issue.labels.iter().any(|had| had.to_lowercase() == name)
        };
        if let Some(labels) = &wanted.labels {
            for label in labels.add.iter().filter(|label| !has(label)) {
                let tag = format!("{at}/tag/{}", encode_component(&label.id));
                self.call::<Value>("POST", &tag, None).await?;
            }
            for label in labels.remove.iter().filter(|label| has(label)) {
                let tag = format!("{at}/tag/{}", encode_component(&label.id));
                self.call::<Value>("DELETE", &tag, None).await?;
            }
        }
        self.issue(task).await
    }

    /// One still to do moves to its list's first custom status named for work under way, else its first custom status of all.
    pub(super) async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        if !unstarted(issue.status.category) {
            return Ok(Started::left_as_it_is(issue));
        }
        let task = named(&issue.id, "task")?;
        let list = self.list_of_task(issue).await?;
        let statuses = list.statuses();
        let any = |status: &&StatusAnswer| {
            status.kind() == Some("custom") && category_of(status) == StatusCategory::Started
        };
        let now = statuses.iter().find(|status| status.under_way());
        let into = now.or_else(|| statuses.iter().find(any));
        let into = into.ok_or_else(|| {
            let message = "Its list has no status for work in progress";
            failed(Reason::Rejected, message)
        })?;
        let to = json!({ "status": into.status });
        self.call::<Value>("PUT", &format!("/task/{task}"), Some(&to))
            .await?;
        Ok(Started {
            moved: true,
            status: into.said(),
        })
    }
}
