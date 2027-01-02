//! What only memory knows of the agents at work: whose sessions run, what is on its way to one, and how far this computer
//! lets more start. It is kept where places are given out (`crates/workflow`, busy), made after the reads are, and asked by
//! them through [`Minding`].

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_store::live::LeftShown;
use althar_rt_workers::enrolled::{NoWorkers, WorkersHere};
use althar_wire::generated::PlacesWhy;

use super::Agent;
use super::queue::Waiter;

/// A session on a task's thread, as it stands.
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub agent: Agent,
    pub thread_id: String,
    pub session_id: String,
    /// Which agent it is of, by its id.
    pub of: String,
    pub in_turn: bool,
    /// It takes a turn once it is given one: it isn't stopping, nor is another taking its place.
    pub takes_turns: bool,
    /// What it left running.
    pub left: Vec<LeftShown>,
    /// What it left running is at work: it used the CPU lately, or started lately.
    pub left_works: bool,
    /// Who leads from its next turn, where that was changed.
    pub next_lead: Option<LeadChoice>,
    /// Its next turn waits for its account's usage to reset.
    pub out: Option<Out>,
}

/// An account out of usage, until its reset.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub agent_id: String,
    pub account_id: String,
    pub until: String,
}

/// How many agents this computer lets work for now, of the person's number, and why fewer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capacity {
    pub count: i64,
    pub why: Option<PlacesWhy>,
}

/// What of the waiting work doesn't stand where its kind would.
#[derive(Clone, Debug, Default)]
pub struct Standings {
    /// The tasks whose place freed while more of them waited: theirs first, where its agent held it, here or on that worker.
    pub owed: HashMap<String, HashSet<Option<String>>>,
    /// The tasks the person started anyway: what waits of them stands as what the person did.
    pub anyway: HashSet<String>,
}

/// Whoever keeps it.
pub trait Minds: Send + Sync {
    /// The agents whose work was let start and isn't under way yet: read before anything of the store or the sessions is.
    fn on_their_way(&self) -> Vec<Agent>;

    /// The sessions on tasks' threads.
    fn sessions(&self) -> Vec<Session>;

    /// The turns running sessions wait to give.
    fn turns(&self) -> Vec<Waiter>;

    fn standings(&self) -> Standings;

    fn capacity(&self, configured: i64) -> Capacity;

    /// Why a task is held back for now, where it would have a place by the person's number.
    fn held_back(&self, task_id: &str) -> Option<PlacesWhy>;

    /// The tasks whose leads are starting on each of the workspace's workers, by the worker's id.
    fn claims(&self) -> HashMap<String, HashSet<String>>;

    /// The worker a task's work waited for as the queue was last looked at.
    fn waits_for_worker(&self, task_id: &str) -> Option<String>;

    fn is_online(&self) -> bool;
}

/// Nobody at work, with every place there is and the computer online.
struct Nobody;

impl Minds for Nobody {
    fn on_their_way(&self) -> Vec<Agent> {
        Vec::new()
    }

    fn sessions(&self) -> Vec<Session> {
        Vec::new()
    }

    fn turns(&self) -> Vec<Waiter> {
        Vec::new()
    }

    fn standings(&self) -> Standings {
        Standings::default()
    }

    fn capacity(&self, configured: i64) -> Capacity {
        Capacity {
            count: configured,
            why: None,
        }
    }

    fn held_back(&self, _: &str) -> Option<PlacesWhy> {
        None
    }

    fn claims(&self) -> HashMap<String, HashSet<String>> {
        HashMap::new()
    }

    fn waits_for_worker(&self, _: &str) -> Option<String> {
        None
    }

    fn is_online(&self) -> bool {
        true
    }
}

type Tasks = Arc<Mutex<HashSet<String>>>;

fn locked(tasks: &Tasks) -> MutexGuard<'_, HashSet<String>> {
    tasks.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who keeps it, once they are there; until then nobody is at work. Cloning it shares it.
#[derive(Clone, Default)]
pub struct Minding {
    minds: Arc<OnceLock<Arc<dyn Minds>>>,
    /// The tasks whose next pull request Althar opens by itself, their round over (ADR-034).
    opening: Tasks,
    /// The workspace's workers, once they are there.
    workers: Arc<OnceLock<Arc<dyn WorkersHere>>>,
    /// The most memory each worker has said free since this workspace started, in MiB.
    free: Arc<Mutex<HashMap<String, i64>>>,
}

impl Minding {
    /// The workspace's workers are these from here on; the first to say so does.
    pub fn workers_are(&self, workers: Arc<dyn WorkersHere>) {
        let _ = self.workers.set(workers);
    }

    /// The workspace's workers: none until they are there.
    pub fn workers(&self) -> &dyn WorkersHere {
        match self.workers.get() {
            Some(workers) => &**workers,
            None => &NoWorkers,
        }
    }

    /// The most memory a worker has said free since this workspace started, `free` among it: a default that stays put as tasks
    /// start against one report.
    pub fn most_free(&self, worker_id: &str, free: Option<i64>) -> i64 {
        let mut seen = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(free) = free {
            let most = seen.entry(worker_id.to_owned()).or_default();
            *most = free.max(*most);
        }
        seen.get(worker_id).copied().unwrap_or(0)
    }

    /// `minds` keeps it from here on; the first to say so does.
    pub fn is_by(&self, minds: Arc<dyn Minds>) {
        let _ = self.minds.set(minds);
    }

    pub fn now(&self) -> &dyn Minds {
        match self.minds.get() {
            Some(minds) => &**minds,
            None => &Nobody,
        }
    }

    /// Whether a task's next pull request is on its way: the task is under way until it opens or can't.
    pub fn opens_next(&self, task_id: &str) -> bool {
        locked(&self.opening).contains(task_id)
    }

    /// A task's next pull request is on its way, until what this gives is dropped.
    pub fn opening_next(&self, task_id: &str) -> OpeningNext {
        locked(&self.opening).insert(task_id.to_owned());
        OpeningNext {
            among: self.opening.clone(),
            task_id: task_id.to_owned(),
        }
    }
}

/// A task's next pull request, on its way.
pub struct OpeningNext {
    among: Tasks,
    task_id: String,
}

impl Drop for OpeningNext {
    fn drop(&mut self) {
        locked(&self.among).remove(&self.task_id);
    }
}
