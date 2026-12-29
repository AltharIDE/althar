//! What an issue's fields can be set to, as its workflow and its project have them.

use althar_kit::js::trim;

use super::answers::{Name, Named, Transition, Transitions, User, assignee_of, project_of};
use super::jql::distinct;
use super::{Jira, issue_path};
use crate::errors::ConnectorFailed;
use crate::model::{Choice, ChosenField, Issue, IssueField};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    /// The statuses issues of one type go through.
    struct OfType { statuses: Vec<Name> }

    /// One of a project's versions: those released or archived are no fix version for new work.
    struct Version { id: String, name: String, released?: bool, archived?: bool }

    pub(super) struct IssueType { id: String, name: String, subtask?: bool }

    /// A project's issue types, as each edition lists them: Cloud's under `issueTypes`, Data Center's under `values`, a page at a
    /// time.
    pub(super) struct IssueTypes {
        types("issueTypes")?: Vec<IssueType>,
        values?: Vec<IssueType>,
    }
}

althar_kit::js::patterns! {
    SPACES = new(r"\s+");
}

impl IssueTypes {
    /// Those an issue can be filed as: a sub-task needs a parent.
    pub(super) fn filed(self) -> impl Iterator<Item = IssueType> {
        let types = self.types.or(self.values).unwrap_or_default().into_iter();
        types.filter(|kind| kind.subtask != Some(true))
    }
}

/// A label as Jira can hold it: one word, so its spaces become hyphens.
pub fn jira_label_of(label: &str) -> String {
    SPACES.replace_all(trim(label), "-")
}

/// Names once each, in any case, as first given, each a choice by itself.
fn once(names: impl Iterator<Item = String>) -> Vec<Choice> {
    let mut seen: Vec<String> = Vec::new();
    let mut each = Vec::new();
    for name in names {
        let key = name.to_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            each.push(Choice::new(&name, &name));
        }
    }
    each
}

/// Jira makes any label it is given: the one wanted, as Jira can hold it, and those given.
fn labels_with(labels: &[String], wanted: Option<&str>) -> Vec<Choice> {
    let asked = wanted.map(jira_label_of).filter(|label| !label.is_empty());
    let labels = distinct(labels.iter().cloned().chain(asked));
    labels
        .iter()
        .map(|label| Choice::new(label, label))
        .collect()
}

impl Jira {
    /// The types of issue a project files, as it lists them.
    pub(super) async fn types_in(&self, project: &str) -> Result<IssueTypes, ConnectorFailed> {
        let project = encode_component(project);
        self.get(&format!("/issue/createmeta/{project}/issuetypes"))
            .await
    }

    /// The transitions its workflow offers an issue now, those it marks unavailable left out.
    pub(super) async fn transitions_of(
        &self,
        issue: &Issue,
    ) -> Result<Vec<Transition>, ConnectorFailed> {
        let path = format!("{}/transitions", issue_path(&issue.reference));
        let Transitions { mut transitions } = self.get(&path).await?;
        transitions.retain(|each| each.available != Some(false));
        Ok(transitions)
    }

    /// Those an issue can be assigned to that a name finds, where `whose` is an issue (`issueKey=`) or a project (`project=`).
    async fn assignable(
        &self,
        whose: String,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let by = if self.cloud { "query" } else { "username" };
        let wanted = wanted.map(trim).filter(|wanted| !wanted.is_empty());
        let named = wanted.map(|wanted| format!("&{by}={}", encode_component(wanted)));
        let users: Vec<User> = self
            .get(&format!(
                "/user/assignable/search?{whose}&maxResults=50{}",
                named.unwrap_or_default()
            ))
            .await?;
        Ok(users.iter().map(assignee_of).collect())
    }

    pub(super) async fn choices_in(
        &self,
        project: &str,
        field: ChosenField,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let id = encode_component(project);
        let at = format!("/project/{id}");
        Ok(match field {
            // Any its issues of any type can be in, once each.
            ChosenField::Status => {
                let types: Vec<OfType> = self.get(&format!("{at}/statuses")).await?;
                let statuses = types.into_iter().flat_map(|kind| kind.statuses);
                once(statuses.map(|status| status.name))
            }
            ChosenField::Labels => labels_with(&[], wanted),
            ChosenField::Assignee => self.assignable(format!("project={id}"), wanted).await?,
            // Its fix versions still to come: those released or archived are done with.
            ChosenField::Milestone => {
                let versions: Vec<Version> = self.get(&format!("{at}/versions")).await?;
                let over = |one: &Version| one.released == Some(true) || one.archived == Some(true);
                let versions = versions.into_iter().filter(|version| !over(version));
                versions.map(|one| Choice::new(one.id, one.name)).collect()
            }
            ChosenField::Components => {
                let components: Vec<Named> = self.get(&format!("{at}/components")).await?;
                let components = components.into_iter();
                components
                    .map(|one| Choice::new(one.id, one.name))
                    .collect()
            }
            // Sub-tasks are left out: one needs a parent to be filed under, and an issue becomes one only by Jira's own Move.
            ChosenField::Type => {
                let types = self.types_in(project).await?.filed();
                types.map(|one| Choice::new(one.id, one.name)).collect()
            }
            ChosenField::Project => return Err(self.refusal_for(IssueField::Project)),
            ChosenField::Cycle => return Err(self.refusal_for(IssueField::Cycle)),
        })
    }

    pub(super) async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        match field {
            // Where its workflow lets it go from where it is, by the status each transition goes into; and where it is.
            ChosenField::Status => {
                let transitions = self.transitions_of(issue).await?.into_iter();
                let now = std::iter::once(issue.status.name.clone());
                Ok(once(now.chain(transitions.map(|each| each.to.name))))
            }
            ChosenField::Labels => Ok(labels_with(&issue.labels, wanted)),
            // Jira finds people by a name rather than listing them: those the issue can be assigned to.
            ChosenField::Assignee => {
                let key = encode_component(&issue.reference);
                self.assignable(format!("issueKey={key}"), wanted).await
            }
            // As its project's, by its key.
            _ => self.choices_in(project_of(issue), field, wanted).await,
        }
    }
}
