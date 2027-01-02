//! Where a project's own rules differ from what new projects start with (Settings › Tasks, `useDifferingProjects.ts`):
//! for each of the template's rows, the projects that have another value, and the way to bring them in line, "Use this
//! in every project". The template only reaches projects made from then on, so a project that has its own is shown,
//! never changed behind the person's back.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Workspace, command_id};
use althar_contract::{Lane, NewProjectDefaults, ProjectList, ProjectRulesView, calls};
use serde_json::{Value, json};

use crate::model::{Scope, State};

/// The keys of the template that a project's rules also have, as both name them.
pub const DEFAULT_KEYS: [&str; 8] = [
    "end",
    "pushCommits",
    "postScreenshots",
    "resolveConflicts",
    "moveIssues",
    "afterMergeReview",
    "usageLimit",
    "accountStrategy",
];

/// A project's value for a key, as the template says it: no choice of how a task ends is a draft, where Althar is
/// connected.
fn value_in(rules: &Value, key: &str) -> Value {
    match &rules[key] {
        Value::Null if key == "end" => json!("draft"),
        value => value.clone(),
    }
}

/// A project whose value for a row is another than the template's.
#[derive(Clone, Debug, PartialEq)]
pub struct Differing {
    pub id: String,
    pub name: String,
    /// What it has, as the template's value for the key.
    pub value: Value,
}

/// A project, by its id, with its own rules watched.
type Ruled = (String, Watch<ProjectRulesView>);

pub struct DifferingProjects {
    workspace: Rc<Workspace>,
    projects: Watch<ProjectList>,
    /// None where the workspace doesn't show a project's rules to this window.
    rules: Option<RefCell<Vec<Ruled>>>,
    /// The row being brought in line, and why the last couldn't be.
    busy: State<(Option<&'static str>, Option<String>)>,
    shown: std::cell::Cell<bool>,
    scope: Scope,
}

impl DifferingProjects {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> DifferingProjects {
        let told = scope.clone();
        DifferingProjects {
            projects: (workspace.reads()).watch(&keys::projects(), true, move || told.changed()),
            rules: (workspace.calls().can_call("GetProjectRules")).then(RefCell::default),
            busy: State::new((None, None), scope),
            shown: std::cell::Cell::new(true),
            scope: scope.clone(),
            workspace,
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
        self.projects.set_shown(shown);
        if let Some(rules) = &self.rules {
            for (_, rules) in rules.borrow().iter() {
                rules.set_shown(shown);
            }
        }
    }

    /// Each project with its own rules, as read so far: every project there is watched, and none that went.
    fn each(&self) -> Vec<(String, String, Rc<ProjectRulesView>)> {
        let (Some(watched), Some(list)) = (&self.rules, self.projects.data()) else {
            return Vec::new();
        };
        let mut watched = watched.borrow_mut();
        watched.retain(|(id, _)| list.projects.iter().any(|project| project.id == *id));
        for project in &list.projects {
            if !watched.iter().any(|(id, _)| *id == project.id) {
                let told = self.scope.clone();
                let read = keys::rules(&project.id);
                let rules = self
                    .workspace
                    .reads()
                    .watch(&read, self.shown.get(), move || {
                        told.changed();
                    });
                watched.push((project.id.clone(), rules));
            }
        }
        (list.projects.iter())
            .filter_map(|project| {
                let (_, rules) = watched.iter().find(|(id, _)| *id == project.id)?;
                Some((project.id.clone(), project.name.clone(), rules.data()?))
            })
            .collect()
    }

    /// By row, the projects that have another value; a row with none isn't there.
    pub fn differing(&self, defaults: &NewProjectDefaults) -> Vec<(&'static str, Vec<Differing>)> {
        let each: Vec<(String, String, Value)> = (self.each().into_iter())
            .map(|(id, name, rules)| {
                let rules = serde_json::to_value(&*rules).unwrap_or_default();
                (id, name, rules)
            })
            .collect();
        let defaults = serde_json::to_value(defaults).unwrap_or_default();
        (DEFAULT_KEYS.into_iter())
            .map(|key| {
                let differ = (each.iter())
                    .map(|(id, name, rules)| Differing {
                        id: id.clone(),
                        name: name.clone(),
                        value: value_in(rules, key),
                    })
                    .filter(|one| one.value != defaults[key])
                    .collect::<Vec<_>>();
                (key, differ)
            })
            .filter(|(_, differ)| !differ.is_empty())
            .collect()
    }

    /// The row being brought in line.
    pub fn busy(&self) -> Option<&'static str> {
        self.busy.read(|(busy, _)| *busy)
    }

    pub fn failed(&self) -> Option<String> {
        self.busy
            .read(|(busy, failed)| failed.clone().filter(|_| busy.is_none()))
    }

    /// Sets the template's value in every project that has another for the row: busy from the press, each project's rules
    /// show it once the runtime has kept it and they are read again.
    pub fn in_every_project(&self, key: &'static str, defaults: &NewProjectDefaults) {
        let differ = self
            .differing(defaults)
            .into_iter()
            .find(|(row, _)| *row == key)
            .map(|(_, differ)| differ)
            .unwrap_or_default();
        let to = serde_json::to_value(defaults).unwrap_or_default()[key].clone();
        self.busy.set((Some(key), None));
        let sent: Vec<_> = (differ.iter())
            .filter_map(|project| {
                let payload =
                    json!({ "commandId": command_id(), "projectId": project.id, (key): to });
                let payload = serde_json::from_value(payload).ok()?;
                Some((self.workspace.calls()).call::<calls::SetProjectRules>(payload))
            })
            .collect();
        let (busy, workspace) = (self.busy.clone(), self.workspace.clone());
        self.scope.detach(async move {
            let mut failed = None;
            for one in sent {
                if let Err(why) = one.await {
                    failed.get_or_insert(why.words());
                }
            }
            busy.set((None, failed));
            for project in differ {
                let key = keys::rules(&project.id).key;
                workspace.reads().refetch(&key, Lane::Immediate);
            }
        });
    }
}
