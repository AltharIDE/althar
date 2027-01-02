//! What a task's fields can be set to: its list's statuses and people, its space's tags, its workspace's types.

use super::answers::{DEFAULT_TYPE, User, said};
use super::lists::ListAnswer;
use super::{ClickUp, failed, named, not_found, numbered, unchanged};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{Choice, ChosenField, Issue, IssueField};
use crate::shape::shape;

/// The choice that puts a task back to ClickUp's own type.
const DEFAULT_TYPE_ID: &str = "task";

shape! {
    struct InTeam { team_id?: Option<String> }
}

/// A field's choices: a list's, or a workspace's types.
#[derive(Clone, Copy)]
enum Of {
    Status,
    Labels,
    Assignee,
    Type,
}

fn choices_of(field: ChosenField) -> Result<Of, ConnectorFailed> {
    let field = match field {
        ChosenField::Status => return Ok(Of::Status),
        ChosenField::Labels => return Ok(Of::Labels),
        ChosenField::Assignee => return Ok(Of::Assignee),
        ChosenField::Type => return Ok(Of::Type),
        ChosenField::Project => IssueField::Project,
        ChosenField::Milestone => IssueField::Milestone,
        ChosenField::Cycle => IssueField::Cycle,
        ChosenField::Components => IssueField::Components,
    };
    Err(unchanged(field).unwrap_or_else(|| {
        let message = format!("ClickUp has no choices to list for a task’s {field}");
        failed(Reason::Rejected, message)
    }))
}

/// A type's choice as ClickUp takes it: 0 for its own Task, as its docs say, else the workspace's id for it.
pub(super) fn type_id(choice: &Choice) -> Result<Num, ConnectorFailed> {
    if choice.id == DEFAULT_TYPE_ID {
        return Ok(Num(0.0));
    }
    numbered(&choice.id, "task type")
}

impl ClickUp {
    /// A workspace's task types as choices, ClickUp's own Task first.
    async fn type_choices(&self, team: &str) -> Result<Vec<Choice>, ConnectorFailed> {
        let types = self.types_of(team).await?;
        let types = types.iter().flat_map(|types| types.iter());
        let types = types.map(|(id, name)| Choice::new(id.to_string(), name));
        let own = Choice::new(DEFAULT_TYPE_ID, DEFAULT_TYPE);
        Ok(std::iter::once(own).chain(types).collect())
    }

    /// What a field of a task on a list can be set to.
    async fn choices_on(
        &self,
        list: &ListAnswer,
        field: Of,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let by_name = |name: &String| Choice::new(name, name);
        Ok(match field {
            // A status goes by its name, as ClickUp takes it.
            Of::Status => {
                let statuses = list.statuses().iter().map(|status| &status.status);
                statuses.map(by_name).collect()
            }
            Of::Labels => match list.space() {
                None => Vec::new(),
                Some(space) => self.tags_of(space).await?.iter().map(by_name).collect(),
            },
            Of::Assignee => {
                let members = self.members_of(&list.id).await?;
                members.iter().map(User::choice).collect()
            }
            Of::Type => self.type_choices(&self.team_of_list(list).await?).await?,
        })
    }

    pub(super) async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let field = choices_of(field)?;
        if matches!(field, Of::Type) {
            let task = named(&issue.id, "task")?;
            let on: InTeam = self.get(&format!("/task/{task}")).await?;
            let missing = || not_found("task’s workspace", &issue.id);
            let team = said(&on.team_id).ok_or_else(missing)?;
            return self.type_choices(team).await;
        }
        self.choices_on(&self.list_of_task(issue).await?, field)
            .await
    }

    pub(super) async fn choices_in(
        &self,
        container: &str,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let field = choices_of(field)?;
        self.choices_on(&self.list_of(container).await?, field)
            .await
    }
}

impl User {
    fn choice(&self) -> Choice {
        let also = [said(&self.username), said(&self.email)];
        let also = also.into_iter().flatten().filter(|word| !word.is_empty());
        Choice {
            also: Some(also.cloned().collect()),
            ..Choice::new(self.id(), self.login())
        }
    }
}
