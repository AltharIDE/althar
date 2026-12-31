//! What of the places only memory keeps: what is on its way, the turns that wait to be given, and what a decision goes by
//! beside the store. It is what the reads ask ([`Minds`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::Queue;
use althar_kit::machine::pressure::{Admission, Short};
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_read::standing::line::Agent;
use althar_rt_read::standing::line::minding::{Capacity, Minds, Session, Standings};
use althar_rt_read::standing::line::queue::Waiter;
use althar_wire::generated::PlacesWhy;

use super::agents::Agents;

/// A turn a running session waits to give.
#[derive(Clone, Debug)]
pub(super) struct Turn {
    pub waiter: Waiter,
    pub session_id: String,
}

/// A place given to a turn that waited, until its session asks for it.
#[derive(Clone, Debug)]
pub(super) struct Given {
    pub session_id: String,
    pub agent: Agent,
}

/// What a thread's left running used of the CPU when last read.
#[derive(Clone, Debug)]
pub(super) struct Sampled {
    pub pid: Option<u32>,
    pub at: i64,
    /// Each process of its agent's tree with its CPU time then; none where it couldn't be read.
    pub tree: Option<BTreeMap<u32, u64>>,
    /// When it last showed real use.
    pub busy_at: i64,
    /// It counts as at work.
    pub works: bool,
}

#[derive(Default)]
pub(super) struct Kept {
    /// The agents whose work was let start and is on its way, by how many hold each.
    starting: HashMap<Agent, usize>,
    /// Turns waiting for a place, by their thread, in the order they first asked. Each is kept on its thread too
    /// (`waits_for_place`), what it delivers in the thread's queue, so a restart starts its agent again once there is one.
    pub turns: Vec<(String, Turn)>,
    /// By thread, the places given to turns that waited, each counted among what is on its way.
    pub given: HashMap<String, Given>,
    /// Tasks with work waiting while another of their agents held a place, each with where: once it frees, that work has it before
    /// anything else that waits, over the number too, as it was the task's.
    pub owed: HashMap<String, HashSet<Option<String>>>,
    /// Tasks whose place, kept only by what their agents left running, went to work let in while no agent was at work: it is
    /// theirs no more to go on in at once, until their work has a place by its turn, or what they left running keeps none.
    pub lent: HashSet<String>,
    /// The tasks the person started anyway: what of theirs waits stands as what the person did, until it has a place.
    pub anyway: HashSet<String>,
    /// The tasks held back as the queue was last looked at, each with why.
    pub held_back: HashMap<String, PlacesWhy>,
    /// The tasks that waited for their worker as the queue was last looked at, each with that worker.
    pub for_worker: HashMap<String, String>,
    /// The tasks whose leads' sessions are starting on each worker, from the moment each was let start there until its start ends:
    /// a worker says it runs a task only once it is asked to ready it, so leads let start at once must not all find room there.
    pub claims: HashMap<String, HashSet<String>>,
    /// The finished tasks whose idle leads are being let go, so the older worker they held takes what waits for it.
    pub releasing: HashSet<String>,
    /// The threads whose agents at rest are being let go for their worker's update.
    pub resting: HashSet<String>,
    pub sampled: HashMap<String, Sampled>,
    pub admission: Admission,
}

impl Kept {
    pub fn is_on_its_way(&self, agent: &Agent) -> bool {
        self.starting.contains_key(agent)
    }

    fn let_go(&mut self, agent: &Agent) {
        match self.starting.get_mut(agent) {
            Some(holds) if *holds > 1 => *holds -= 1,
            _ => {
                self.starting.remove(agent);
            }
        }
    }

    /// The turn a thread waits to give, taken from what waits.
    pub fn take_turn(&mut self, thread_id: &str) -> Option<Turn> {
        let at = self.turns.iter().position(|(on, _)| on == thread_id)?;
        Some(self.turns.remove(at).1)
    }

    pub fn turn(&self, thread_id: &str) -> Option<&Turn> {
        let mut turns = self.turns.iter();
        turns.find_map(|(on, turn)| (on == thread_id).then_some(turn))
    }

    /// A thread's turn has its place, kept for its session until it asks for it: it waits no more in the same moment, so a
    /// session that ends finds it in one or the other.
    pub fn gives(&mut self, thread_id: &str, session_id: String, agent: Agent) {
        self.take_turn(thread_id);
        *self.starting.entry(agent.clone()).or_default() += 1;
        let given = Given { session_id, agent };
        if let Some(before) = self.given.insert(thread_id.to_owned(), given) {
            self.let_go(&before.agent);
        }
    }

    /// Whether a session's place is still kept for it.
    pub fn is_given(&self, thread_id: &str, session_id: &str) -> bool {
        let given = self.given.get(thread_id);
        given.is_some_and(|given| given.session_id == session_id)
    }

    /// A thread's turn waits, in the place it has among the others where it waited already.
    pub fn turn_waits(&mut self, thread_id: String, turn: Turn) {
        match self.turns.iter_mut().find(|(on, _)| *on == thread_id) {
            Some((_, waits)) => *waits = turn,
            None => self.turns.push((thread_id, turn)),
        }
    }
}

pub(super) struct Mind {
    agents: Arc<dyn Agents>,
    connectivity: Connectivity,
    /// Whether any place is given out.
    gives: AtomicBool,
    /// Held while a place is decided on, from before what it goes by is read until what it lets start is held.
    pub deciding: Mutex<()>,
    kept: Mutex<Kept>,
    pub wakes: Queue<()>,
    /// Wakes the reading of how hard this computer works, which rests while nothing works or waits.
    pub pressed: Queue<()>,
}

impl Mind {
    pub fn new(agents: Arc<dyn Agents>, connectivity: Connectivity, gives: bool) -> Self {
        Self {
            agents,
            connectivity,
            gives: AtomicBool::new(gives),
            deciding: Mutex::default(),
            kept: Mutex::default(),
            wakes: Queue::sliding(1),
            pressed: Queue::sliding(1),
        }
    }

    /// Whether any place is given out, read under a decision.
    pub fn gives(&self) -> bool {
        self.gives.load(Ordering::Relaxed)
    }

    /// Gives no place from here on: one being decided on is given first.
    pub fn closes(&self) {
        let _deciding = self.decide();
        self.gives.store(false, Ordering::Relaxed);
    }

    pub fn agents(&self) -> &dyn Agents {
        &*self.agents
    }

    pub fn connectivity(&self) -> &Connectivity {
        &self.connectivity
    }

    pub fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One decision at a time.
    pub fn decide(&self) -> MutexGuard<'_, ()> {
        self.deciding.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn wake(&self) {
        self.wakes.offer(());
        self.pressed.offer(());
    }

    /// A place held for an agent until what it is held for is under way.
    pub fn hold(self: &Arc<Self>, agent: &Agent) -> Hold {
        self.hold_in(&mut self.kept(), agent)
    }

    /// The same, where what is kept is held already.
    pub fn hold_in(self: &Arc<Self>, kept: &mut Kept, agent: &Agent) -> Hold {
        *kept.starting.entry(agent.clone()).or_default() += 1;
        self.held(agent.clone())
    }

    /// A place counted already, held from here on by what this gives.
    pub fn held(self: &Arc<Self>, agent: Agent) -> Hold {
        Hold {
            mind: self.clone(),
            agent,
        }
    }
}

/// A place held for work on its way. Dropped, it is let go of: by then what it started counts by itself.
pub struct Hold {
    mind: Arc<Mind>,
    agent: Agent,
}

impl std::fmt::Debug for Hold {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("Hold").field(&self.agent).finish()
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.mind.kept().let_go(&self.agent);
        self.mind.wake();
    }
}

impl Minds for Mind {
    fn on_their_way(&self) -> Vec<Agent> {
        let mut on_their_way: Vec<Agent> = self.kept().starting.keys().cloned().collect();
        on_their_way.sort();
        on_their_way
    }

    fn sessions(&self) -> Vec<Session> {
        let on_tasks = self.agents.on_tasks().into_iter();
        let kept = self.kept();
        on_tasks
            .map(|on| Session {
                left_works: (kept.sampled.get(&on.session.thread_id)).is_none_or(|read| read.works),
                ..on.session
            })
            .collect()
    }

    fn turns(&self) -> Vec<Waiter> {
        let kept = self.kept();
        kept.turns
            .iter()
            .map(|(_, turn)| turn.waiter.clone())
            .collect()
    }

    fn standings(&self) -> Standings {
        let kept = self.kept();
        Standings {
            owed: kept.owed.clone(),
            anyway: kept.anyway.clone(),
        }
    }

    fn capacity(&self, configured: i64) -> Capacity {
        let kept = self.kept();
        Capacity {
            count: kept.admission.capacity(configured),
            why: kept.admission.why(configured).map(|short| match short {
                Short::Memory => PlacesWhy::Memory,
                Short::Cpu => PlacesWhy::Cpu,
            }),
        }
    }

    fn held_back(&self, task_id: &str) -> Option<PlacesWhy> {
        self.kept().held_back.get(task_id).copied()
    }

    fn claims(&self) -> HashMap<String, HashSet<String>> {
        self.kept().claims.clone()
    }

    fn waits_for_worker(&self, task_id: &str) -> Option<String> {
        self.kept().for_worker.get(task_id).cloned()
    }

    fn is_online(&self) -> bool {
        self.connectivity.is_online()
    }
}
