//! A task filed on one of ClickUp's lists.

use althar_kit::clock::iso_of_millis;
use althar_kit::js::trim;
use serde_json::json;

use super::answers::{OnList, Task, moment_of, priority_number, said};
use super::changes::{due_at, people};
use super::{CLICKUP_TRACKING, ClickUp, failed, named, unchanged};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::fields;
use crate::model::{Issue, NewIssue};
use crate::shape::shape;

shape! {
    struct Parent { list: OnList }
}

impl ClickUp {
    /// A subtask is filed with its parent, on its parent's list: ClickUp's docs say the parent must be on the list it is filed on.
    async fn on_its_parents_list(&self, parent: &str, list: &str) -> Result<(), ConnectorFailed> {
        let Parent { list: on } = self.get(&format!("/task/{parent}")).await?;
        if on.id == list {
            return Ok(());
        }
        let where_it_is = said(&on.name).map(|name| format!(", {name}"));
        let message = format!(
            "A ClickUp subtask is filed on its parent’s list{}: file it there",
            where_it_is.unwrap_or_default()
        );
        Err(failed(Reason::Rejected, message))
    }

    /// Those of the labels asked for that the list's space has. A tag is its space's: only those the space has are put on, read
    /// only when some are asked for.
    async fn tags_for(
        &self,
        list: &str,
        labels: &[String],
    ) -> Result<Vec<String>, ConnectorFailed> {
        let wanted = labels.iter().map(|label| trim(label).to_lowercase());
        let wanted: Vec<String> = wanted.filter(|label| !label.is_empty()).collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let list = self.list_of(list).await?;
        let had = match list.space() {
            None => Vec::new(),
            Some(space) => self.tags_of(space).await?,
        };
        let known = |label: &String| had.iter().find(|name| name.to_lowercase() == *label);
        Ok(wanted.iter().filter_map(known).cloned().collect())
    }

    pub(super) async fn create(
        &self,
        container: &str,
        draft: &NewIssue,
    ) -> Result<Issue, ConnectorFailed> {
        let list = named(container, "list")?;
        let with = draft.fields.clone().unwrap_or_default();
        let after = |field: &_| !CLICKUP_TRACKING.creates.contains(field);
        if let Some(field) = with.fields().into_iter().find(after) {
            let after = || {
                let message = format!("ClickUp files a task without its {field}: it is set after");
                failed(Reason::Rejected, message)
            };
            return Err(unchanged(field).unwrap_or_else(after));
        }
        let assignee = with
            .assignee
            .iter()
            .flatten()
            .flat_map(|change| &change.add);
        let assignees = people(assignee.map(|person| &person.id))?;
        let due = with.due.as_ref().and_then(Option::as_ref);
        let due = due.map(|day| due_at(day)).transpose()?;
        let parent = with.parent.iter().flatten().next();
        let parent = parent.map(|parent| named(&parent.id, "task")).transpose()?;
        if let Some(parent) = parent {
            self.on_its_parents_list(parent, list).await?;
        }
        let tags = self.tags_for(list, &draft.labels).await?;
        let level = draft.priority.and_then(priority_number);
        let filing = fields([
            ("name", Some(json!(draft.title))),
            ("markdown_content", Some(json!(draft.body))),
            ("tags", (!tags.is_empty()).then(|| json!(tags))),
            ("priority", level.map(|level| json!(level))),
            (
                "assignees",
                (!assignees.is_empty()).then(|| json!(assignees)),
            ),
            ("due_date", due.map(|due| json!(due))),
            ("due_date_time", due.map(|_| json!(false))),
            (
                "status",
                with.status.as_ref().map(|status| json!(status.id)),
            ),
            ("parent", parent.map(|parent| json!(parent))),
        ]);
        let at = format!("/list/{list}/task");
        let task: Task = self.call("POST", &at, Some(&filing)).await?;
        // Filed: a failed read of it now is no reason to file it again, so it is as ClickUp answered the filing.
        let now = self.http.now();
        if let Ok(issue) = self.issue(&task.id).await {
            return Ok(issue);
        }
        let now = iso_of_millis(now);
        let issue = task.plainly();
        let updated_at = moment_of(said(&task.date_updated));
        Ok(Issue {
            body: if issue.body.is_empty() {
                draft.body.clone()
            } else {
                issue.body
            },
            created_at: Some(issue.created_at.unwrap_or_else(|| now.clone())),
            updated_at: updated_at.unwrap_or(now),
            ..issue
        })
    }
}
