//! Changing an issue on GitHub: each field the way its API takes it.

use serde_json::{Value, json};

use super::answers::IssueAnswer;
use super::issues::{Named, no_field, parsed};
use super::{GITHUB_TRACKING, GitHub, PRODUCT};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{as_number, fields};
use crate::model::{AddRemove, Choice, Issue, IssueChange, IssueField, cant_change};
use crate::products::escapes::encode_component;

/// Why an issue isn't taken out of its parent: GitHub's REST API says nothing of an issue's parent to take it from.
const PARENT_KEPT: &str =
    "it can put a GitHub issue under another, but not yet take one out of its parent";

/// Puts an issue on a project board; one already on it is the item it has.
const ADD_TO_PROJECT: &str = "mutation($project: ID!, $content: ID!) {
  addProjectV2ItemById(input: { projectId: $project, contentId: $content }) { item { id } }
}";

/// Takes an issue's item off a project board.
const DELETE_PROJECT_ITEM: &str = "mutation($project: ID!, $item: ID!) {
  deleteProjectV2Item(input: { projectId: $project, itemId: $item }) { deletedItemId }
}";

althar_kit::js::patterns! {
    /// GitHub's refusal of a parent an issue has already.
    UNDER_IT_ALREADY = any_case(r"duplicate sub-issues");
}

/// The fields an issue's own address takes, as it takes them.
fn edit_of(wanted: &IssueChange) -> Value {
    // Open, or closed with a reason: done, or not planned.
    let state = wanted.status.as_ref().map(|status| status.id.as_str());
    let state = state.or(wanted.close.then_some("completed"));
    let closed = state.filter(|state| *state != "open");
    let milestone = wanted.milestone.as_ref().map(|milestone| {
        let milestone = milestone.as_ref();
        milestone.map_or(Value::Null, |milestone| as_number(&milestone.id))
    });
    fields([
        ("title", wanted.title.as_ref().map(|title| json!(title))),
        ("body", wanted.description.as_ref().map(|text| json!(text))),
        (
            "state",
            state.map(|_| json!(if closed.is_some() { "closed" } else { "open" })),
        ),
        ("state_reason", closed.map(|reason| json!(reason))),
        // Everyone off at once; people put on or taken off go one way each, so others stay.
        (
            "assignees",
            (wanted.assignee == Some(None)).then(|| json!([])),
        ),
        ("milestone", milestone),
        ("type", wanted.kind.as_ref().map(|kind| json!(kind.name))),
    ])
}

impl GitHub {
    async fn send(
        &self,
        method: &str,
        at: &str,
        body: Option<&Value>,
    ) -> Result<(), ConnectorFailed> {
        self.http.json::<Value>(method, at, body).await?;
        Ok(())
    }

    pub(super) async fn update(
        &self,
        issue: &Issue,
        wanted: &IssueChange,
    ) -> Result<Issue, ConnectorFailed> {
        if let Some(field) = GITHUB_TRACKING.unchangeable(wanted) {
            let why = no_field(field).unwrap_or("GitHub’s issues haven’t the field");
            return Err(cant_change(PRODUCT, field, why));
        }
        if wanted.parent == Some(None) {
            return Err(cant_change(PRODUCT, IssueField::Parent, PARENT_KEPT));
        }
        let at = self.issue_at(&issue.reference)?;
        // A parent that isn't a GitHub issue is said before anything changes.
        let parent = wanted.parent.iter().flatten().next();
        let parent = parent.map(|parent| parsed(&parent.reference)).transpose()?;
        let edit = edit_of(wanted);
        if edit.as_object().is_some_and(|edit| !edit.is_empty()) {
            self.send("PATCH", &at, Some(&edit)).await?;
        }
        self.assign(&at, wanted.assignee.iter().flatten().next())
            .await?;
        self.label(&at, wanted.labels.as_ref()).await?;
        // A board is one more it is on: GitHub's issue can be on several, and the others stay.
        match &wanted.project {
            None => {}
            Some(None) => self.off_boards(&issue.reference).await?,
            Some(Some(project)) => self.on_board(&at, project).await?,
        }
        // Under the parent, in place of any it had; the parent may be in another of the owner's repositories.
        if let Some((Named { owner, name }, number)) = parent {
            let under = format!("{}/issues/{number}/sub_issues", self.repo(&[owner, name]));
            let child = json!({ "sub_issue_id": as_number(&issue.id), "replace_parent": true });
            match self.send("POST", &under, Some(&child)).await {
                // One under it already is where it was asked to be.
                Err(refused)
                    if refused.reason == Reason::Rejected
                        && UNDER_IT_ALREADY.test(&refused.message) => {}
                put => put?,
            }
        }
        self.issue(&issue.reference).await
    }

    /// People put on or taken off: one already on, or already off, is left as it is.
    async fn assign(&self, at: &str, people: Option<&AddRemove>) -> Result<(), ConnectorFailed> {
        let Some(AddRemove { add, remove }) = people else {
            return Ok(());
        };
        let at = format!("{at}/assignees");
        for (method, people) in [("POST", add), ("DELETE", remove)] {
            if people.is_empty() {
                continue;
            }
            let ids: Vec<&str> = people.iter().map(|person| person.id.as_str()).collect();
            let body = json!({ "assignees": ids });
            self.send(method, &at, Some(&body)).await?;
        }
        Ok(())
    }

    async fn label(&self, at: &str, labels: Option<&AddRemove>) -> Result<(), ConnectorFailed> {
        let Some(AddRemove { add, remove }) = labels else {
            return Ok(());
        };
        if !add.is_empty() {
            let names: Vec<&str> = add.iter().map(|label| label.name.as_str()).collect();
            let body = json!({ "labels": names });
            self.send("POST", &format!("{at}/labels"), Some(&body))
                .await?;
        }
        for label in remove {
            let off = format!("{at}/labels/{}", encode_component(&label.name));
            match self.send("DELETE", &off, None).await {
                // One already off is nothing to take off.
                Err(refused) if refused.reason == Reason::NotFound => {}
                taken => taken?,
            }
        }
        Ok(())
    }

    /// Puts an issue on a project board, by the issue's node id; one already on it stays as it is.
    async fn on_board(&self, at: &str, project: &Choice) -> Result<(), ConnectorFailed> {
        let issue: IssueAnswer = self.http.get(at).await?;
        let item = json!({ "project": project.id, "content": issue.node_id });
        self.mutate(ADD_TO_PROJECT, item).await
    }

    /// Takes an issue off every project board it is on.
    async fn off_boards(&self, reference: &str) -> Result<(), ConnectorFailed> {
        for item in self.board_items(reference).await? {
            let item = json!({ "project": item.project.id, "item": item.id });
            self.mutate(DELETE_PROJECT_ITEM, item).await?;
        }
        Ok(())
    }
}
