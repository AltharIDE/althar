//! Linear's issues as they are filed, changed, and started with their task.

use serde_json::{Map, Value, json};

use super::answers::{
    Created, Done, DoneTo, ISSUE_FIELDS, IssueAnswer, Nodes, OfIssue, OfTeam, States, Updated,
    priority_number,
};
use super::choices::{LabelAnswer, StateAnswer, TeamOf, on_the_board};
use super::{Linear, PRODUCT, rejected};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Fields, fields};
use crate::model::{
    AddRemove, Choice, Issue, IssueChange, NewIssue, Priority, Started, Status, StatusCategory,
    one_assignee, unstarted,
};

/// Who a change leaves an issue assigned to, as Linear's one `assigneeId`: the one added in place of whoever had it; null where
/// it takes off the one who has it, or everyone; and nothing said where it takes off someone else.
fn assignee_input(change: Option<&Option<AddRemove>>, assigned: &[&str]) -> Option<Value> {
    let change = change?.as_ref();
    if let Some(added) = one_assignee(change) {
        return Some(json!(added.id));
    }
    let off = |change: &AddRemove| {
        let mut off = change.remove.iter();
        off.any(|person| assigned.contains(&person.id.as_str()))
    };
    change.is_none_or(off).then_some(Value::Null)
}

/// The fields a filing and a change both set, as Linear's inputs take them. A milestone is in one project: given without a
/// project, it puts the issue in its own, as Linear would refuse it in another or none.
fn fields_input(change: &IssueChange, assigned: &[&str]) -> Fields {
    let id = |choice: &Option<Choice>| json!(choice.as_ref().map(|choice| &choice.id));
    let milestone = change.milestone.iter().flatten().next();
    let within = milestone.and_then(|milestone| milestone.within.as_ref());
    let project = change.project.as_ref().map(id);
    let input = fields([
        ("stateId", change.status.as_ref().map(|to| json!(to.id))),
        (
            "assigneeId",
            assignee_input(change.assignee.as_ref(), assigned),
        ),
        ("projectId", project.or_else(|| within.map(|id| json!(id)))),
        ("projectMilestoneId", change.milestone.as_ref().map(id)),
        ("cycleId", change.cycle.as_ref().map(id)),
        (
            "parentId",
            (change.parent.as_ref()).map(|parent| json!(parent.as_ref().map(|parent| &parent.id))),
        ),
        ("estimate", change.estimate.map(|estimate| json!(estimate))),
        ("dueDate", change.due.as_ref().map(|due| json!(due))),
    ]);
    object(input)
}

fn object(input: Value) -> Fields {
    match input {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

/// What an issue is filed with beside its title, body, labels and priority: what is set, as there is nothing yet to take off.
pub fn create_input(change: &IssueChange) -> Fields {
    let mut input = fields_input(change, &[]);
    input.retain(|_, value| !value.is_null());
    input
}

/// A change as Linear's `IssueUpdateInput` takes it, to an issue assigned to those `assigned` names by id; closed into
/// `closed_into` where it closes without a status of its own.
pub fn change_input(change: &IssueChange, assigned: &[&str], closed_into: Option<&str>) -> Fields {
    let closed_into = closed_into.filter(|_| change.status.is_none());
    let mut input = object(fields([
        ("title", change.title.as_ref().map(|title| json!(title))),
        (
            "description",
            change.description.as_ref().map(|text| json!(text)),
        ),
        ("stateId", closed_into.map(|state| json!(state))),
        (
            "priority",
            change.priority.map(|level| json!(priority_number(level))),
        ),
    ]));
    input.extend(fields_input(change, assigned));
    let ids = |labels: &[Choice]| -> Option<Value> {
        let ids: Vec<&String> = labels.iter().map(|label| &label.id).collect();
        (!ids.is_empty()).then(|| json!(ids))
    };
    let labels = change.labels.as_ref();
    input.extend(object(fields([
        ("addedLabelIds", labels.and_then(|labels| ids(&labels.add))),
        (
            "removedLabelIds",
            labels.and_then(|labels| ids(&labels.remove)),
        ),
    ])));
    input
}

/// The labels a name each matches, in any case, as Linear's own picker matches them: a name it has no label for is left off.
fn label_ids_of<'a>(labels: &'a [LabelAnswer], names: &[String]) -> Vec<&'a str> {
    let mut ids: Vec<&str> = Vec::new();
    for name in names {
        let name = althar_kit::js::trim(name).to_lowercase();
        let named =
            |label: &&LabelAnswer| label.group != Some(true) && label.name.to_lowercase() == name;
        if let Some(label) = labels.iter().find(named)
            && !ids.contains(&label.id.as_str())
        {
            ids.push(&label.id);
        }
    }
    ids
}

impl Linear {
    pub(super) async fn create(
        &self,
        team: &str,
        issue: &NewIssue,
    ) -> Result<Issue, ConnectorFailed> {
        // Linear takes labels by id, and makes none from a name: the team's and the workspace's are read only when some are
        // asked for.
        let labels = if issue.labels.is_empty() {
            Vec::new()
        } else {
            self.team_labels(team).await?
        };
        let labels = label_ids_of(&labels, &issue.labels);
        let level = issue.priority.filter(|level| *level != Priority::None);
        let mut input = object(fields([
            ("teamId", Some(json!(team))),
            ("title", Some(json!(issue.title))),
            ("description", Some(json!(issue.body))),
            ("labelIds", (!labels.is_empty()).then(|| json!(labels))),
            ("priority", level.map(|level| json!(priority_number(level)))),
        ]));
        input.extend(issue.fields.as_ref().map(create_input).unwrap_or_default());
        let query = format!(
            "mutation($input: IssueCreateInput!) {{ issueCreate(input: $input) {{ success issue {{ ...IssueFields }} }} }} {ISSUE_FIELDS}"
        );
        let filed = self
            .http
            .graphql(&self.url, &query, json!({ "input": input }));
        let Created::<DoneTo>(filed) = filed.await?;
        if !filed.success {
            return Err(rejected("Linear did not file the issue"));
        }
        // Filed, by Linear's word, without saying which: an answer Althar can't read, never a refusal.
        let unsaid = || {
            let message = "Linear filed the issue without saying which";
            ConnectorFailed::new(PRODUCT, Reason::InvalidResponse, message)
        };
        let filed = filed.issue.flatten().map(IssueAnswer::issue);
        filed.ok_or_else(unsaid)
    }

    pub(super) async fn update(
        &self,
        issue: &Issue,
        wanted: &IssueChange,
    ) -> Result<Issue, ConnectorFailed> {
        // Closed is done: its team's first completed state, by its place on the board.
        let closed_into = if wanted.close && wanted.status.is_none() {
            let states = self.states(TeamOf::Issue(&issue.id)).await?;
            let done = states.into_iter().find(|state| state.kind == "completed");
            let missing = || rejected("Its team has no completed state");
            Some(done.ok_or_else(missing)?.id)
        } else {
            None
        };
        let assigned = issue.assignees.iter().map(|person| person.id.as_str());
        let assigned: Vec<&str> = assigned.collect();
        let input = change_input(wanted, &assigned, closed_into.as_deref());
        let query = format!(
            "mutation($id: String!, $input: IssueUpdateInput!) {{ issueUpdate(id: $id, input: $input) {{ success issue {{ ...IssueFields }} }} }} {ISSUE_FIELDS}"
        );
        let edit = json!({ "id": issue.id, "input": input });
        let changed = self.http.graphql(&self.url, &query, edit);
        let Updated::<DoneTo>(changed) = changed.await?;
        if !changed.success {
            return Err(rejected("Linear did not change it"));
        }
        // Changed, by Linear's word: read again where it didn't say how it stands now.
        match changed.issue.flatten() {
            Some(changed) => Ok(changed.issue()),
            None => self.issue(&issue.reference).await,
        }
    }

    /// Into the team's first started state, by its position on the board: In Progress, before In Review.
    pub(super) async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        if !unstarted(issue.status.category) {
            return Ok(Started::left_as_it_is(issue));
        }
        let query = "query($id: String!) { issue(id: $id) { team { states(first: 100) { nodes { id name type position } } } } }";
        let states = self
            .http
            .graphql(&self.url, query, json!({ "id": issue.id }));
        let OfIssue::<OfTeam<States<Nodes<Vec<StateAnswer>>>>>(OfTeam(States(Nodes(states)))) =
            states.await?;
        let started = states.into_iter().filter(|state| state.kind == "started");
        let state = started.min_by(on_the_board);
        let state = state.ok_or_else(|| rejected("Its team has no started state"))?;
        let query = "mutation($id: String!, $stateId: String!) { issueUpdate(id: $id, input: { stateId: $stateId }) { success } }";
        let to = json!({ "id": issue.id, "stateId": state.id });
        let moved = self.http.graphql(&self.url, query, to);
        let Updated::<Done>(Done { success }) = moved.await?;
        if !success {
            return Err(rejected("Linear did not move it"));
        }
        Ok(Started {
            moved: true,
            status: Status {
                name: state.name,
                category: StatusCategory::Started,
            },
        })
    }
}
