//! The runs there are, as this launch of Althar keeps them: those shown, in the order they started, and what the last of
//! those that left the list printed, which is still read from their cards.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use super::launch::{Launch, ShownLaunch, locked};

/// How many runs that left the list are kept, for what they printed.
const KEPT_AFTER: usize = 24;

#[derive(Default)]
struct Held {
    launches: Vec<Arc<Launch>>,
    left_behind: VecDeque<Arc<Launch>>,
    /// Tasks something is starting to run from, by how many: their folders stay while it does (ADR-056).
    starting_from: HashMap<String, usize>,
    /// By project, the last change of its runs, by its number among all their changes.
    changed: HashMap<String, u64>,
}

/// The runs there are, and who is told of them.
pub(super) struct Runs {
    held: Mutex<Held>,
    /// How many times a project's runs changed.
    changes: watch::Sender<u64>,
}

/// The projects' runs as they change, for one who watches: each project's whole, as they are when they are taken, so one
/// who takes them slowly is told of each once, and nothing waits for them meanwhile.
pub struct Changes {
    runs: Arc<Runs>,
    changed: watch::Receiver<u64>,
    seen: u64,
}

impl Changes {
    /// The projects whose runs changed since it was last asked, what changed longest ago first, once there are any. None
    /// where the runtime is gone.
    pub async fn next(&mut self) -> Option<Vec<(String, Vec<ShownLaunch>)>> {
        let seen = self.seen;
        self.seen = *self.changed.wait_for(|now| *now > seen).await.ok()?;
        let mut projects: Vec<(u64, String)> = {
            let held = locked(&self.runs.held);
            let since = held.changed.iter().filter(|(_, at)| **at > seen);
            since.map(|(id, at)| (*at, id.clone())).collect()
        };
        projects.sort();
        let shown = projects.into_iter().map(|(_, project)| {
            let runs = self.runs.of_project(&project);
            (project, runs)
        });
        Some(shown.collect())
    }
}

/// Held while something starts from a task's folder.
pub(super) struct StartingFrom {
    runs: Arc<Runs>,
    task_id: String,
}

impl Drop for StartingFrom {
    fn drop(&mut self) {
        let mut held = locked(&self.runs.held);
        if let Some(count) = held.starting_from.get_mut(&self.task_id) {
            *count -= 1;
            if *count == 0 {
                held.starting_from.remove(&self.task_id);
            }
        }
    }
}

impl Runs {
    pub fn new() -> Self {
        Self {
            held: Mutex::default(),
            changes: watch::Sender::new(0),
        }
    }

    /// Their changes from now on.
    pub fn watch(self: &Arc<Self>) -> Changes {
        let changed = self.changes.subscribe();
        let seen = *changed.borrow();
        Changes {
            runs: self.clone(),
            changed,
            seen,
        }
    }

    pub fn add(&self, launch: Arc<Launch>) {
        locked(&self.held).launches.push(launch);
    }

    /// The one of this id on the list.
    pub fn get(&self, id: &str) -> Option<Arc<Launch>> {
        let held = locked(&self.held);
        held.launches.iter().find(|one| one.id == id).cloned()
    }

    /// The one of this id, on the list or lately off it.
    pub fn known(&self, id: &str) -> Option<Arc<Launch>> {
        let held = locked(&self.held);
        let mut known = held.launches.iter().chain(&held.left_behind);
        known.find(|one| one.id == id).cloned()
    }

    /// Those on the list that `wanted` says, in the order they started.
    pub fn those(&self, wanted: impl Fn(&Launch) -> bool) -> Vec<Arc<Launch>> {
        let held = locked(&self.held);
        let all = held.launches.iter().filter(|one| wanted(one));
        all.cloned().collect()
    }

    /// Takes one off the list as if it never was, as one that didn't come to run.
    pub fn remove(&self, id: &str) {
        locked(&self.held).launches.retain(|one| one.id != id);
    }

    /// Takes a run off the list, keeping what it printed to read, and what it prints still as its group stops.
    pub fn forget(&self, launch: &Arc<Launch>) {
        let mut held = locked(&self.held);
        held.launches.retain(|one| one.id != launch.id);
        held.left_behind.retain(|one| one.id != launch.id);
        held.left_behind.push_back(launch.clone());
        while held.left_behind.len() > KEPT_AFTER {
            held.left_behind.pop_front();
        }
    }

    /// A project's, as a client is shown them.
    pub fn of_project(&self, project_id: &str) -> Vec<ShownLaunch> {
        let ours = self.those(|one| one.project_id == project_id);
        ours.iter().map(|one| one.shown()).collect()
    }

    /// Tells who watches what the project runs now.
    pub fn tell(&self, project_id: &str) {
        self.changes.send_modify(|changes| {
            *changes += 1;
            let mut held = locked(&self.held);
            held.changed.insert(project_id.to_owned(), *changes);
        });
    }

    /// Marks a task as being started from, until what this gives is let go of.
    pub fn starting_from(self: &Arc<Self>, task_id: &str) -> StartingFrom {
        let mut held = locked(&self.held);
        *held.starting_from.entry(task_id.to_owned()).or_default() += 1;
        StartingFrom {
            runs: self.clone(),
            task_id: task_id.to_owned(),
        }
    }

    /// Whether something runs from a task's folder that started since `since`, or is starting to.
    pub fn using(&self, task_id: &str, since: &str) -> bool {
        let held = locked(&self.held);
        held.starting_from.contains_key(task_id)
            || held.launches.iter().any(|one| {
                one.task_id.as_deref() == Some(task_id)
                    && one.started_at.as_str() >= since
                    && one.is_going()
            })
    }
}
