//! The runs there are, as this launch of Althar keeps them: those shown, in the order they started, and what the last of
//! those that left the list printed, which is still read from their cards.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use super::launch::{Launch, ShownLaunch, locked};
use super::told::{Since, Told};

/// How many runs that left the list are kept, for what they printed.
const KEPT_AFTER: usize = 24;

#[derive(Default)]
struct Held {
    launches: Vec<Arc<Launch>>,
    left_behind: VecDeque<Arc<Launch>>,
    /// Tasks something is starting to run from, by how many: their folders stay while it does (ADR-056).
    starting_from: HashMap<String, usize>,
}

/// The runs there are, and who is told of them.
#[derive(Default)]
pub(super) struct Runs {
    held: Mutex<Held>,
    told: Arc<Told>,
}

/// The projects' runs as they change, for one who watches.
pub struct Changes {
    runs: Arc<Runs>,
    since: Since,
}

impl Changes {
    /// The projects whose runs changed since it was last asked, each with all its runs now, what changed longest ago first,
    /// once there are any.
    pub async fn next(&mut self) -> Vec<(String, Vec<ShownLaunch>)> {
        let changed = self.since.next().await.into_iter();
        let shown = changed.map(|project| {
            let runs = self.runs.of_project(&project);
            (project, runs)
        });
        shown.collect()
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
    /// Their changes from now on.
    pub fn watch(self: &Arc<Self>) -> Changes {
        Changes {
            runs: self.clone(),
            since: self.told.watch(),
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
        self.told.tell(project_id);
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
