//! Home, as a placeholder shows it (the renderer's `features/home`): the projects, and the tasks Home shows across
//! them, each opening its project or its conversation. Worked out of the store's Home selector and its projects.

use althar_store::screens::HomeScreen;
use althar_store::store::Snapshot;
use althar_store::wire::{CollectionKey, KeptObject};
use serde_json::Value;

/// A project as Home lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
}

/// A task as Home lists it, by its card.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
    pub task_id: String,
    pub thread_id: String,
    pub title: String,
    /// Its project's name, where the projects are read.
    pub project: Option<String>,
}

/// What Home shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct HomeView {
    pub projects: Vec<ProjectRow>,
    pub tasks: Vec<TaskRow>,
    /// Every collection it shows is read, or failed, or missing: it draws as itself, never as empty before then.
    pub ready: bool,
}

/// The collections Home holds while it shows: the projects, and each listed project's open cards.
pub fn home_wants(snapshot: &Snapshot) -> Vec<CollectionKey> {
    let mut keys = vec![CollectionKey::Projects];
    if let Some(projects) = snapshot.collections.get(&CollectionKey::Projects.name()) {
        keys.extend(
            projects
                .members
                .iter()
                .map(|project| CollectionKey::open(project.id())),
        );
    }
    keys
}

/// A project's name, as it is listed.
pub fn name_of(project: &KeptObject) -> String {
    project
        .field("project")
        .and_then(|project| project.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// A task's row, from its card; none for a project's own card.
pub fn task_of(card: &KeptObject, snapshot: &Snapshot) -> Option<TaskRow> {
    let task = card.task()?;
    let text = |field: &str| {
        task.get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    Some(TaskRow {
        task_id: card.id().to_owned(),
        thread_id: text("threadId"),
        title: text("title"),
        project: card
            .project_id()
            .and_then(|id| snapshot.projects.get(id))
            .map(|project| name_of(project)),
    })
}

pub fn home_view(home: &HomeScreen, snapshot: &Snapshot) -> HomeView {
    let projects = snapshot
        .collections
        .get(&CollectionKey::Projects.name())
        .map(|view| {
            view.members
                .iter()
                .map(|project| ProjectRow {
                    id: project.id().to_owned(),
                    name: name_of(project),
                })
                .collect()
        })
        .unwrap_or_default();
    HomeView {
        projects,
        tasks: home
            .cards
            .iter()
            .filter_map(|card| task_of(card, snapshot))
            .collect(),
        ready: home.held.read || home.held.failed || home.held.missing,
    }
}
