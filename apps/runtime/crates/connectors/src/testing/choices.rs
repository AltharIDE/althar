//! What a field of the fake's issues can be set to, and an issue with a change made, as the fake's adapters make it.

use althar_kit::js::is_space;

use super::FakeService;
use super::facts::{
    COMPONENTS, CYCLES, LABELS, OPEN_CLOSED, PEOPLE, PROJECTS, Statuses, TEAMS, TYPES, status,
};
use super::state::State;
use crate::errors::ConnectorFailed;
use crate::model::{
    AddRemove, Assignees, Choice, ChosenField, Issue, IssueChange, IssueField, Named, ParentSaid,
    Person, Priority, PrioritySaid, Product, StatusCategory, cant_change,
};

/// Why the fake takes no change of a field it hasn't.
pub(super) const NO_FIELD: &str = "the fake has no such field";

/// Its statuses: a repository's issue is open or closed; any other has a team's.
pub(super) fn statuses_of(issue: &Issue) -> Statuses {
    if issue.reference.contains('#') {
        OPEN_CLOSED
    } else {
        TEAMS
    }
}

/// A priority as the fake says it.
pub(super) fn priority_said(level: Priority) -> PrioritySaid {
    let name = match level {
        Priority::None => "No priority",
        level => level.as_str(),
    };
    PrioritySaid {
        level,
        name: name.to_owned(),
    }
}

/// `type-user-story`: a choice's id, of its name.
fn dashed(prefix: &str, name: &str) -> String {
    let name = name.to_lowercase();
    let words: Vec<&str> = name
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    format!("{prefix}-{}", words.join("-"))
}

/// What a chosen field is of an issue's fields.
fn field_of(field: ChosenField) -> IssueField {
    match field {
        ChosenField::Status => IssueField::Status,
        ChosenField::Labels => IssueField::Labels,
        ChosenField::Assignee => IssueField::Assignee,
        ChosenField::Project => IssueField::Project,
        ChosenField::Milestone => IssueField::Milestone,
        ChosenField::Cycle => IssueField::Cycle,
        ChosenField::Type => IssueField::Type,
        ChosenField::Components => IssueField::Components,
    }
}

fn named(prefix: &str, names: &[&str]) -> Vec<Choice> {
    let choice = |name: &&str| Choice::new(dashed(prefix, name), *name);
    names.iter().map(choice).collect()
}

impl FakeService {
    /// Everyone an issue can be assigned to.
    fn people(&self) -> Vec<Person> {
        let others = PEOPLE.iter().map(|&(id, login, name)| Person {
            id: id.to_owned(),
            login: login.to_owned(),
            name: Some(name.to_owned()),
            bot: false,
        });
        std::iter::once(self.me()).chain(others).collect()
    }

    /// What a field can be set to on the fake, for an issue with these statuses.
    pub(super) fn choices_of(
        &self,
        field: ChosenField,
        statuses: Statuses,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let allowed = field_of(field);
        if !self.tracking.changes.contains(&allowed) {
            return Err(cant_change(self.product, allowed, NO_FIELD));
        }
        Ok(match field {
            ChosenField::Status => {
                let choice = |&(name, _): &(&str, _)| Choice::new(name.to_lowercase(), name);
                statuses.iter().map(choice).collect()
            }
            ChosenField::Labels => named("label", &LABELS),
            ChosenField::Assignee => {
                let people = self.people().into_iter();
                let choice = |person: Person| Choice {
                    also: Some(vec![person.login.clone()]),
                    ..Choice::new(person.id, person.name.unwrap_or(person.login))
                };
                people.map(choice).collect()
            }
            ChosenField::Project => {
                let id = |project: &str| format!("project-{}", project.to_lowercase());
                let choice = |&(project, _): &(&str, _)| Choice::new(id(project), project);
                PROJECTS.iter().map(choice).collect()
            }
            ChosenField::Milestone => self.milestones(),
            ChosenField::Cycle => {
                let choice = |&(name, also): &(&str, [&str; 2])| Choice {
                    also: Some(also.map(str::to_owned).to_vec()),
                    ..Choice::new(format!("cycle-{}", also[0]), name)
                };
                CYCLES.iter().map(choice).collect()
            }
            ChosenField::Type => named("type", &TYPES),
            ChosenField::Components => named("component", &COMPONENTS),
        })
    }

    /// A Linear milestone is its project's; a repository's are its own.
    fn milestones(&self) -> Vec<Choice> {
        let mut choices = Vec::new();
        for (project, milestones) in PROJECTS {
            for name in milestones {
                let id = format!("milestone-{}", name.to_lowercase());
                let mut choice = Choice::new(id, *name);
                if self.product == Product::Linear {
                    choice.within = Some(format!("project-{}", project.to_lowercase()));
                    choice.also = Some(vec![format!("{project} / {name}")]);
                }
                choices.push(choice);
            }
        }
        choices
    }

    /// An issue with a change made; none for a status it hasn't.
    pub(super) fn changed(
        &self,
        state: &mut State,
        found: &Issue,
        wanted: &IssueChange,
    ) -> Option<Issue> {
        let statuses = statuses_of(found);
        let now = match &wanted.status {
            Some(wanted) => {
                let wanted = wanted.name.to_lowercase();
                let is = |one: &&(&str, _)| one.0.to_lowercase() == wanted;
                status(statuses.iter().find(is)?)
            }
            None if wanted.close => {
                let done = |one: &&(&str, _)| one.1 == StatusCategory::Done;
                status(statuses.iter().find(done)?)
            }
            None => found.status.clone(),
        };
        let mut issue = Issue {
            status: now,
            assignees: self.assigned_after(found, wanted),
            ..found.clone()
        };
        if let Some(title) = &wanted.title {
            issue.title.clone_from(title);
        }
        if let Some(description) = &wanted.description {
            issue.body.clone_from(description);
        }
        if let Some(level) = wanted.priority {
            issue.priority = Some(priority_said(level));
        }
        if let Some(labels) = &wanted.labels {
            issue.labels = labels_after(&found.labels, labels);
        }
        let in_one = |choice: &Choice| Named {
            id: choice.id.clone(),
            name: choice.name.clone(),
        };
        if let Some(project) = &wanted.project {
            issue.project = Some(project.as_ref().map(in_one));
        }
        if let Some(milestone) = &wanted.milestone {
            issue.milestone = Some(milestone.as_ref().map(in_one));
        }
        if let Some(cycle) = &wanted.cycle {
            issue.cycle = Some(cycle.as_ref().map(|cycle| cycle.name.clone()));
        }
        if let Some(parent) = &wanted.parent {
            let parent = parent.as_ref();
            let parent = parent.and_then(|parent| state.issue(&parent.reference));
            issue.parent = Some(parent.map(|parent| ParentSaid {
                key: parent.key.clone(),
                title: parent.title.clone(),
            }));
        }
        if wanted.estimate.is_some() {
            issue.estimate = wanted.estimate;
        }
        if let Some(kind) = &wanted.kind {
            issue.kind = Some(Some(kind.name.clone()));
        }
        if let Some(components) = &wanted.components {
            let names = components.iter().map(|component| component.name.clone());
            issue.components = Some(names.collect());
        }
        if wanted.due.is_some() {
            issue.due.clone_from(&wanted.due);
        }
        issue.updated_at = state.now();
        Some(issue)
    }

    fn assigned_after(&self, found: &Issue, wanted: &IssueChange) -> Vec<Person> {
        let asked = match &wanted.assignee {
            None => return found.assignees.clone(),
            Some(None) => return Vec::new(),
            Some(Some(asked)) => asked,
        };
        let in_these =
            |choices: &[Choice], person: &Person| choices.iter().any(|one| one.id == person.id);
        let mut added = self.people();
        added.retain(|person| in_these(&asked.add, person));
        let mut after = found.assignees.clone();
        after.retain(|person| !in_these(&asked.remove, person));
        // One assignee, where the adapter has one: the one added is in place of whoever had it.
        if self.tracking.assignees == Assignees::One {
            return added.pop().map_or(after, |last| vec![last]);
        }
        added.retain(|person| !after.iter().any(|had| had.id == person.id));
        after.append(&mut added);
        after
    }
}

/// Labels after a change: those taken off gone, in any case, then those put on, each once.
fn labels_after(had: &[String], change: &AddRemove) -> Vec<String> {
    let taken_off = |label: &str| {
        let mut remove = change.remove.iter();
        remove.any(|removed| removed.name.to_lowercase() == label.to_lowercase())
    };
    let kept = had.iter().filter(|label| !taken_off(label));
    let added = change.add.iter().map(|label| &label.name);
    let mut labels: Vec<String> = Vec::new();
    for label in kept.chain(added) {
        if !labels.contains(label) {
            labels.push(label.clone());
        }
    }
    labels
}
