//! How many agents are at work at once on this computer, and what waits for a place among them (ADR-032;
//! packages/runtime/src/workflow/busy/busy.ts). Work asks for a place before it starts: a step as it is written down
//! ([`Busy::enter`]), a turn as its session is about to give it ([`turns`]). Without one it waits, in the store or in what its
//! thread has queued, and starts from [`look`] once one frees, in the order the read layer ranks it.
//!
//! One decision is made at a time (`Mind::deciding`), and what it let start is held ([`Hold`]) until the store or its session
//! says it is under way, so two never have the same place. What a task's plan placed on one of the workspace's workers takes that
//! worker's places, by the worker's own number, and none of this computer's.

pub mod agents;
mod entering;
mod letting_go;
mod look;
mod mind;
mod moving;
mod quick_lane;
mod room;
mod sampling;
mod starting;
mod turns;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use althar_kit::background::{Background, Scope};
use althar_kit::machine::size::Size;
use althar_record::Ledger;
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_read::Connection;
use althar_rt_read::standing::line::minding::{Capacity, Minding};
use althar_rt_read::standing::line::queue::{Waiter, Waits};
use althar_rt_read::standing::line::{self, Places};
use althar_rt_store::cards::touch_task;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::live::Live;
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;

use agents::Agents;
pub use entering::{Entering, Follows};
pub use mind::Hold;
use mind::Mind;
pub use sampling::ReadsPressure;
pub use starting::Claim;
pub(crate) use turns::person_said;

/// What the places are kept with.
pub struct Parts {
    pub ledger: Ledger,
    pub machine: Size,
    pub connectivity: Connectivity,
    /// Where the reads ask who is at work: it is told by these places from here on.
    pub minding: Minding,
    /// The sessions, which are made after.
    pub agents: Arc<dyn Agents>,
    /// Whether any place is given out: none is where no task's agent runs, so all that asks for one waits.
    pub gives: bool,
    /// How this computer says how hard it works; without it, as many work as the person's number says.
    pub pressure: Option<ReadsPressure>,
}

/// How many are at work, by what they are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtWork {
    pub leads: usize,
    pub reviews: usize,
}

/// How many agents are at work, how many may be, and how many tasks wait for a place.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub busy: i64,
    /// How many are at work on the workspace's workers, which take none of this computer's places.
    pub on_workers: i64,
    /// The person's number, else what this computer is good for.
    pub configured: i64,
    /// How many may work for now, and why fewer.
    pub capacity: Capacity,
    pub waiting: i64,
}

/// Starts what waited, once it has its place: held until what is let go of here is dropped, by when it counts by itself, or
/// has stopped waiting another way.
pub trait Starts: Send + Sync {
    /// Whether it can start this one: one nobody can yet stays where it is, and stands before nothing.
    fn takes(&self, _waiter: &Waiter) -> bool {
        true
    }

    fn start(&self, waiter: Waiter, place: Hold) -> BoxFuture<'static, Result<(), ActError>>;
}

/// Who starts each kind of waiting work; one of a kind nobody starts yet stays where it is.
#[derive(Default)]
struct Starters {
    steps: OnceLock<Arc<dyn Starts>>,
    answers: OnceLock<Arc<dyn Starts>>,
    rounds: OnceLock<Arc<dyn Starts>>,
}

impl Starters {
    fn of(&self, waits: Waits) -> Option<&OnceLock<Arc<dyn Starts>>> {
        match waits {
            Waits::Step => Some(&self.steps),
            Waits::Answer => Some(&self.answers),
            Waits::Round => Some(&self.rounds),
            Waits::Turn => None,
        }
    }

    /// Whether something that waits can be started: a turn always, by its session.
    fn starts(&self, waiter: &Waiter) -> bool {
        (self.of(waiter.waits)).is_none_or(|one| one.get().is_some_and(|one| one.takes(waiter)))
    }
}

/// The places agents take on this computer, and what waits for them. Cloning it shares it.
#[derive(Clone)]
pub struct Busy(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    machine: Size,
    minding: Minding,
    mind: Arc<Mind>,
    starters: Starters,
    pressure: Option<ReadsPressure>,
    /// What starts work, once the queue is looked at.
    begun: OnceLock<(Background, Scope)>,
    /// What the cards of waiting tasks last said, so they are read again when it changes.
    said: Mutex<String>,
}

impl Busy {
    pub fn new(parts: Parts) -> Self {
        let mind = Arc::new(Mind::new(parts.agents, parts.connectivity, parts.gives));
        parts.minding.is_by(mind.clone());
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            machine: parts.machine,
            minding: parts.minding,
            mind,
            starters: Starters::default(),
            pressure: parts.pressure,
            begun: OnceLock::new(),
            said: Mutex::default(),
        }))
    }

    /// `starts` starts waiting work of a kind from here on; the first to say so does.
    pub fn starts(&self, waits: Waits, starts: Arc<dyn Starts>) {
        if let Some(one) = self.0.starters.of(waits) {
            let _ = one.set(starts);
        }
        self.wake();
    }

    /// Looks at the queue again: a place may have freed, or something waits.
    pub fn wake(&self) {
        self.0.mind.wake();
    }

    /// Looks at the queue again, and has the cards of what waits read again whatever they said: a worker's number changed.
    pub fn says_again(&self) {
        self.0.says_again();
        self.wake();
    }

    /// Gives no place from here on, as Althar quits: what its agents free as they stop is nobody's, and what waits stays as it
    /// stands, for the next launch to start.
    pub fn closes(&self) {
        self.0.mind.closes();
    }

    /// Follows what frees a place, from now on; the queue is looked at from [`Self::launched`].
    pub fn begin(&self, background: &Background, scope: &Scope, live: &Live, ends: &FollowUps) {
        let _ = (self.0.begun).set((background.clone(), scope.child()));
        self.0.follows(ends, scope);
        self.0.hears(background, scope, live);
        self.0.samples(background, scope);
        self.0.lets_go_for_updates(background, scope);
    }

    /// Looks at the queue from here on: the launch is up, all that starts work with it, and what a restart stopped waits again.
    /// Never before, or a look that knew only some of what waits would give a place out of turn.
    pub fn launched(&self) {
        if let Some((background, scope)) = self.0.begun.get() {
            self.0.looks(background, scope);
        }
    }

    /// The places as they stand.
    pub fn now(&self, connection: &Connection) -> Result<Now, ReadError> {
        let inner = &self.0;
        let places = inner.places(connection)?;
        let all = line::queue::waiters(connection, inner.minding.now(), None)?;
        let standings = inner.minding.now().standings();
        let ranked = line::queue::rank(connection, &places.asides, &standings, all)?;
        // A task with an agent at work is running, not waiting, whatever else of it waits: as Up next and its card say.
        let working = places.working();
        let waiting: HashSet<&str> = (ranked.iter())
            .filter(|one| one.line || !working.contains(room::task_of(one)))
            .map(room::task_of)
            .collect();
        Ok(Now {
            busy: places.here().count() as i64,
            on_workers: places.holders.len() as i64 - places.here().count() as i64,
            waiting: waiting.len() as i64,
            configured: places.configured,
            capacity: places.capacity,
        })
    }

    /// How many leads, their helpers among them, and how many reviewers are at work: in a step or a turn, or starting one. A
    /// task kept at work only by what its agents left running is none of them.
    pub fn at_work(&self, connection: &Connection) -> Result<AtWork, ReadError> {
        let places = self.0.places(connection)?;
        let holders = places.holders.iter().filter(|holder| !holder.is_kept());
        let (reviews, leads): (Vec<_>, Vec<_>) = holders.partition(|holder| holder.agent.review);
        Ok(AtWork {
            leads: leads.len(),
            reviews: reviews.len(),
        })
    }

    /// Starts a task's work that waits for a place now, as the person's own start, which never waits: false where nothing of
    /// it waits.
    pub async fn start_now(&self, task_id: &str) -> Result<bool, ActError> {
        let (inner, task) = (self.0.clone(), task_id.to_owned());
        let read = (self.0.reads).run(Lane::Interactive, move |connection| {
            let all = line::queue::waiters(connection, inner.minding.now(), None)?;
            Ok(all.iter().any(|one| one.agent.task_id == task))
        });
        if !read.await? {
            return Ok(false);
        }
        self.0.mind.kept().anyway.insert(task_id.to_owned());
        self.wake();
        Ok(true)
    }
}

impl Inner {
    /// Who holds the places now, and how many there are.
    fn places(&self, connection: &Connection) -> Result<Places, ReadError> {
        line::places(connection, self.machine, &self.minding)
    }

    /// Has a task's card read again, whatever becomes of it: what follows from it stands.
    async fn touch(&self, task_id: &str) {
        let task = task_id.to_owned();
        let touched = (self.ledger).write(None, move |writing| touch_task(writing, &task));
        if let Err(error) = touched.await {
            tracing::debug!(error = %error, "A waiting task's card was not read again");
        }
    }
}
