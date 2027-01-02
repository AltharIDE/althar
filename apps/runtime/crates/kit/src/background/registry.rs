//! The runtime's background work, started by name (packages/runtime/src/kit/background/background.ts;
//! docs/plans/refactor.md, 2.1): each loop that wakes on a timer, a queue or the record growing, and the work a round
//! hands to a task of its own. It runs in the scope it is started in, so it stops, fails and is interrupted with it; the
//! registry only knows of it. A loop says where its rounds are (`Loop::round`), the moment it gathers after waking among
//! them, sleeps through the registry (`Loop::sleep`, on the runtime's clock), which a tick cuts short, and takes whatever
//! else wakes it through it: from a queue (`take`), the record growing (`listen`) and each event it hears (`stream`),
//! each a queue offered to in the step that wakes it, so a wake that came is the loop's work already, from the moment it
//! comes to the end of the round it starts; one whose first round comes first makes its queue its own before it
//! (`claim`), and a back-off after a round that failed rests (`rest`). So a test can wait until nothing is under way
//! (`settled`), and run a timer loop's next round now rather than wait for its time (`tick`). Nothing in the app waits
//! on either or ticks: there a sleep is the clock's alone, a take the queue's, and a round only counts.
//!
//! Where it goes further than the TypeScript: a sleep whose end the clock has reached is work under way, though its loop
//! hasn't run since, so a test that moves a stepped clock and settles waits for the round the move made due, as
//! Effect's `TestClock.adjust` runs it before it returns.

use std::any::Any;
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fmt::Display;
use std::future::{Future, poll_fn};
use std::panic::AssertUnwindSafe;
use std::pin::pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::Poll;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::latch::Latch;
use super::queue::{Closed, Queue, Taken, Waiting};
use super::scope::Scope;
use super::startup::AfterOpen;
use crate::clock::{Clock, SharedClock, Sleep, SystemClock};

/// Whether what a round or a piece of work gave back is a failure, and what it said: a round that fails ends a timer
/// loop with its failure, and the tick that asked for it fails as it did.
pub trait Outcome {
    /// What it failed with, in words; none where it didn't fail.
    fn failure(&self) -> Option<String>;
}

impl Outcome for () {
    fn failure(&self) -> Option<String> {
        None
    }
}

impl Outcome for Infallible {
    fn failure(&self) -> Option<String> {
        match *self {}
    }
}

impl<T, E: Display> Outcome for Result<T, E> {
    fn failure(&self) -> Option<String> {
        self.as_ref().err().map(ToString::to_string)
    }
}

/// None is no failure: a stream whose queue was shut down ended as it should.
impl<T: Outcome> Outcome for Option<T> {
    fn failure(&self) -> Option<String> {
        self.as_ref().and_then(Outcome::failure)
    }
}

/// How work ended: with what it gave back, interrupted (its scope closed, or it was interrupted), or panicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit<T> {
    Done(T),
    Interrupted,
    Panicked(String),
}

impl<T> Exit<T> {
    /// What it gave back, where it ended by itself.
    pub fn done(self) -> Option<T> {
        match self {
            Exit::Done(value) => Some(value),
            _ => None,
        }
    }

    /// Whether it was interrupted.
    pub fn is_interrupted(&self) -> bool {
        matches!(self, Exit::Interrupted)
    }
}

/// Why a tick's round won't come, or how it went.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TickError {
    /// No loop runs by that name, or it is work forked once, with no rounds to ask for.
    #[error("{0}")]
    NoSuchWork(String),
    /// The round failed, or the loop failed before it: with what it said.
    #[error("{0}")]
    Failed(String),
    /// The round panicked, or the loop did before it.
    #[error("{0}")]
    Died(String),
    /// The loop ended, or was stopped, before the round was over.
    #[error("{0}")]
    Ended(String),
}

/// Background work as the registry knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkInfo {
    pub name: String,
    /// In a round now.
    pub busy: bool,
    /// How many rounds it has been through.
    pub rounds: u64,
    /// A tick asked for a round that isn't over yet.
    pub ticked: bool,
}

/// When a timer loop's first round comes (`Background::every`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum First {
    /// After its interval, as `Effect.repeat` runs one.
    Interval,
    /// At once.
    Now,
    /// After a wait of its own.
    After(Duration),
}

/// How a round, or work, ended, as a tick is told it.
#[derive(Debug, Clone)]
enum Ended {
    Succeeded,
    Failed(String),
    Died(String),
    Interrupted,
}

impl Ended {
    fn of<T>(exit: &Exit<T>, failure: fn(&T) -> Option<String>) -> Self {
        match exit {
            Exit::Done(value) => failure(value).map_or(Ended::Succeeded, Ended::Failed),
            Exit::Interrupted => Ended::Interrupted,
            Exit::Panicked(said) => Ended::Died(said.clone()),
        }
    }
}

/// What a tick that waited for a round is told where the work ended or was stopped before that round was over.
fn before(name: &str, ended: &Ended) -> TickError {
    match ended {
        Ended::Failed(said) => TickError::Failed(said.clone()),
        Ended::Died(said) => TickError::Died(said.clone()),
        Ended::Succeeded | Ended::Interrupted => TickError::Ended(format!(
            "{name} ended before the round a tick asked for was over."
        )),
    }
}

/// What a panic said.
pub fn panic_said(panic: &(dyn Any + Send)) -> String {
    if let Some(said) = panic.downcast_ref::<&str>() {
        (*said).to_owned()
    } else if let Some(said) = panic.downcast_ref::<String>() {
        said.clone()
    } else {
        "panicked".to_owned()
    }
}

/// One part of a round, kept apart (`contained`, packages/runtime/src/store/instance/failures.ts): what it gave back, or
/// none where it panicked, which is logged and ends neither the round nor its loop.
pub async fn contained<T>(part: impl Future<Output = T>) -> Option<T> {
    match AssertUnwindSafe(part).catch_unwind().await {
        Ok(done) => Some(done),
        Err(panic) => {
            tracing::error!(said = panic_said(&*panic), "A part of a round panicked");
            None
        }
    }
}

struct Entry {
    name: String,
    /// A loop, with rounds a tick asks for; else work forked once (`fork`), one round from fork to end.
    is_loop: bool,
    busy: u32,
    /// Sleeping through the registry now: between rounds, or gathering in one.
    sleeping: u32,
    /// When each of its sleeps now ends on the clock: one whose end has come is under way.
    sleeps: Vec<(u64, i64)>,
    rounds: u64,
    /// The rounds it will have been through once the round the last tick asked for is over.
    ticked_to: u64,
    /// Opened by a tick: what its sleeps wait on, besides the clock, until the round the tick asked for is over.
    tick: Arc<Latch>,
    /// The ticks waiting for their round: each told as it ends, or as the work ends before it.
    waiting: Vec<(u64, oneshot::Sender<Result<(), TickError>>)>,
    /// Its task has begun and run to its first wait: until then, what it was started for is under way, though it hasn't
    /// reached a round.
    started: bool,
    /// The queues it takes its work from (`take`, `listen`, `stream`, `claim`): what waits in one is its work.
    queues: Vec<Arc<dyn Waiting>>,
    /// It took something from one of them whose round hasn't begun yet.
    holding: bool,
    /// Waiting out a back-off (`rest`): settled, whatever waits in its queues.
    resting: u32,
    /// Its last sleep between rounds ended, and nothing was taken since: the next round is a timer's, never late.
    timed: bool,
    /// The thread its task runs on now (`here`), or 0 where it waits. Seen from another, nothing else says it is under way
    /// between a round and the sleep after it, or a sleep and its round. One that runs where who looks does called it.
    stepping: Arc<AtomicUsize>,
}

impl Entry {
    fn new(name: &str, is_loop: bool) -> Self {
        Self {
            name: name.to_owned(),
            is_loop,
            busy: u32::from(!is_loop),
            sleeping: 0,
            sleeps: Vec::new(),
            rounds: 0,
            ticked_to: 0,
            tick: Arc::default(),
            waiting: Vec::new(),
            started: !is_loop,
            queues: Vec::new(),
            holding: false,
            resting: 0,
            timed: false,
            stepping: Arc::default(),
        }
    }

    /// Nothing of it is under way: no round, nothing taken that hasn't begun its round, nothing waiting in its queues
    /// (unless it waits out a back-off), and no sleep whose end has come.
    fn idle(&self, now: i64) -> bool {
        self.busy == 0
            && self.started
            && !self.holding
            && (self.resting > 0 || self.queues.iter().all(|queue| queue.waiting() == 0))
            && self.sleeps.iter().all(|(_, end)| *end > now)
    }

    fn steps_elsewhere(&self) -> bool {
        let on = self.stepping.load(Ordering::Acquire);
        on != 0 && on != here()
    }

    fn info(&self) -> WorkInfo {
        WorkInfo {
            name: self.name.clone(),
            busy: self.busy > 0,
            rounds: self.rounds,
            ticked: !self.waiting.is_empty(),
        }
    }
}

struct State {
    /// What runs, in the order it was started.
    entries: BTreeMap<u64, Entry>,
    made: u64,
    sleeps_made: u64,
    /// How many turns of the scheduler a round waits for before it begins: none, but where a test says (`late`).
    late: usize,
    /// Opened, and made again, each time a round ends or work goes: what `settled` waits on between its looks.
    changed: Arc<Latch>,
}

/// This thread, as no other running now is known: never 0.
fn here() -> usize {
    thread_local!(static MARK: u8 = const { 0 });
    MARK.with(|mark| std::ptr::from_ref(mark).addr())
}

/// Something changed that `settled` looks at again.
fn change(changed: &mut Arc<Latch>) {
    std::mem::take(changed).open();
}

/// What it took no longer waits for its round: it begins one, or the loop went back to waiting without one.
fn let_go(entry: &mut Entry, changed: &mut Arc<Latch>) {
    if entry.holding {
        entry.holding = false;
        change(changed);
    }
}

impl State {
    /// A round ends: the ticks it was asked for are told how it went, and once the last is, the next sleep is whole again.
    fn round_ended(&mut self, id: u64, ended: &Ended) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        entry.busy = entry.busy.saturating_sub(1);
        entry.rounds += 1;
        let rounds = entry.rounds;
        let (over, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut entry.waiting)
            .into_iter()
            .partition(|(to, _)| *to <= rounds);
        entry.waiting = waiting;
        if entry.rounds >= entry.ticked_to && entry.tick.is_open() {
            entry.tick = Arc::default();
        }
        let told = match ended {
            Ended::Succeeded => Ok(()),
            other => Err(before(&entry.name, other)),
        };
        for (_, tell) in over {
            let _ = tell.send(told.clone());
        }
        change(&mut self.changed);
    }

    /// Work goes as its task ends: what still waits for a round of it is told why there won't be one.
    fn gone(&mut self, id: u64, ended: &Ended) {
        if let Some(entry) = self.entries.remove(&id) {
            for (_, tell) in entry.waiting {
                let _ = tell.send(Err(before(&entry.name, ended)));
            }
        }
        change(&mut self.changed);
    }
}

struct Shared {
    state: Mutex<State>,
    clock: SharedClock,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A piece of work started through the registry: wait for its end, or interrupt it.
pub struct Work<T> {
    handle: tokio::task::JoinHandle<Exit<T>>,
    token: CancellationToken,
}

impl<T> Work<T> {
    /// Interrupts it, as its scope closing would: it ends `Interrupted` once it reaches an await.
    pub fn interrupt(&self) {
        self.token.cancel();
    }

    /// Whether it has ended.
    pub fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }

    /// How it ended, once it has.
    pub async fn join(self) -> Exit<T> {
        match self.handle.await {
            Ok(exit) => exit,
            Err(error) if error.is_panic() => Exit::Panicked(panic_said(&*error.into_panic())),
            Err(_) => Exit::Interrupted,
        }
    }
}

/// While it is held, each round begins only after some turns of the scheduler (`Background::late`).
#[must_use = "rounds are late only while this is held"]
pub struct Late {
    shared: Arc<Shared>,
    was: usize,
}

impl Drop for Late {
    fn drop(&mut self) {
        self.shared.lock().late = self.was;
    }
}

/// How much longer work that must finish has, once its scope closes (`Background::finish`): a few seconds inside the 20 the
/// app gives the runtime to stop, so what it did is written before the store is let go of.
pub const FINISHES_WITHIN: Duration = Duration::from_secs(15);

/// The registry. Each runtime has one of its own, so what a test reads is its runtime's; work started outside a runtime
/// is known to the process's (`Background::process`).
#[derive(Clone)]
pub struct Background {
    shared: Arc<Shared>,
}

impl Background {
    /// A registry of its own, knowing only what is started through it, sleeping on `clock`.
    pub fn new(clock: SharedClock) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    entries: BTreeMap::new(),
                    made: 0,
                    sleeps_made: 0,
                    late: 0,
                    changed: Arc::default(),
                }),
                clock,
            }),
        }
    }

    /// The process's registry, on the computer's clock: for work started outside a runtime.
    pub fn process() -> &'static Background {
        static PROCESS: OnceLock<Background> = OnceLock::new();
        PROCESS.get_or_init(|| Background::new(SystemClock::shared()))
    }

    /// The clock its loops sleep on.
    pub fn clock(&self) -> &SharedClock {
        &self.shared.clock
    }

    fn register(&self, name: &str, is_loop: bool) -> u64 {
        let mut state = self.shared.lock();
        state.made += 1;
        let id = state.made;
        state.entries.insert(id, Entry::new(name, is_loop));
        id
    }

    /// Spawns it in `scope`, known from the moment it is spawned until it ends; `failure` says whether what it gave back
    /// is a failure, for the ticks waiting on it, and `grace` how much longer it has once it is interrupted. It comes boxed:
    /// each hand it passed through on its way would hold it whole on the stack of whoever starts it.
    fn spawn<T: Send + 'static>(
        &self,
        id: u64,
        scope: &Scope,
        work: BoxFuture<'static, T>,
        failure: fn(&T) -> Option<String>,
        grace: Option<Duration>,
    ) -> Work<T> {
        let token = scope.token.child_token();
        let stop = token.clone();
        let gone = Gone {
            shared: self.shared.clone(),
            id,
            ended: Ended::Interrupted,
        };
        let stopped = async move {
            // Interrupted before it began, it never does.
            if let Some(grace) = grace
                && !stop.is_cancelled()
            {
                stop.cancelled().await;
                tokio::time::sleep(grace).await;
            }
            stop.cancelled().await;
        };
        let task = async move {
            let mut gone = gone;
            let exit = tokio::select! {
                biased;
                () = stopped => Exit::Interrupted,
                done = AssertUnwindSafe(work).catch_unwind() => match done {
                    Ok(value) => Exit::Done(value),
                    Err(panic) => Exit::Panicked(panic_said(&*panic)),
                },
            };
            gone.ended = Ended::of(&exit, failure);
            drop(gone);
            exit
        };
        // The one place the runtime spawns a task: everything else starts by name, here.
        #[allow(clippy::disallowed_methods)]
        let handle = scope.tracker.spawn(task);
        Work { handle, token }
    }

    /// Starts a loop by name in `scope`: `work` is given its `Loop`, where its rounds are and what it sleeps and takes
    /// through. It must be called within a tokio runtime.
    pub fn run<F, Fut, T>(&self, name: &str, scope: &Scope, work: F) -> Work<T>
    where
        F: FnOnce(Loop) -> Fut,
        Fut: Future<Output = T> + Send + 'static,
        T: Outcome + Send + 'static,
    {
        let id = self.register(name, true);
        let looping = Loop {
            shared: self.shared.clone(),
            id,
        };
        let begun = looping.clone();
        let mut work = Box::pin(work(looping));
        let mut begun = Some(begun);
        let stepping = (self.shared.lock().entries.get(&id))
            .map(|entry| entry.stepping.clone())
            .unwrap_or_default();
        // Begun once its first step is over, not before it: that step says what wakes it (its queue, its sleep, its round), and
        // on another thread `settled` could look in between and find nothing of it under way.
        let work = Box::pin(std::future::poll_fn(move |context| {
            stepping.store(here(), Ordering::Release);
            let step = work.as_mut().poll(context);
            if let Some(begun) = begun.take() {
                begun.begin();
            }
            stepping.store(0, Ordering::Release);
            step
        }));
        self.spawn(id, scope, work, T::failure, None)
    }

    /// Starts a loop as `run` does, that puts down what it holds before it goes: a scope that closes, or an interrupt, waits
    /// for it, no longer than `FINISHES_WITHIN`. For a process Althar owns, asked to go before it is killed. The work hears
    /// its scope close itself (`Scope::closing`); between its rounds nothing of it is under way, however long it holds on.
    pub fn hold<F, Fut>(&self, name: &str, scope: &Scope, work: F) -> Work<()>
    where
        F: FnOnce(Loop) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let id = self.register(name, true);
        let looping = Loop {
            shared: self.shared.clone(),
            id,
        };
        let begun = looping.clone();
        let work = work(looping);
        let held = Box::pin(async move {
            begun.begin();
            work.await;
        });
        self.spawn(id, scope, held, |()| None, Some(FINISHES_WITHIN))
    }

    /// Starts a loop by name that runs `round`, then sleeps `interval` on the clock, for as long as its scope lasts. Its
    /// first round comes as `first` says. A round that fails ends the loop with what it gave back.
    pub fn every<F, Fut, T>(
        &self,
        name: &str,
        scope: &Scope,
        interval: Duration,
        first: First,
        mut round: F,
    ) -> Work<T>
    where
        F: FnMut() -> Fut + Send + 'static,
        Fut: Future<Output = T> + Send,
        T: Outcome + Send + 'static,
    {
        self.run(name, scope, move |looping| async move {
            match first {
                First::Now => {}
                First::Interval => looping.sleep(interval).await,
                First::After(wait) => looping.sleep(wait).await,
            }
            loop {
                let done = looping.round(round()).await;
                if done.failure().is_some() {
                    return done;
                }
                looping.sleep(interval).await;
            }
        })
    }

    /// Starts one piece of work by name in `scope`: a round of its own from the moment it is forked until it ends. For
    /// what a round hands to a task of its own, so whatever waits for the round waits for it too.
    /// Forked once, it has no ticks to tell how it went, so what it gives back is any value.
    pub fn fork<F, T>(&self, name: &str, scope: &Scope, work: F) -> Work<T>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let id = self.register(name, false);
        self.spawn(id, scope, Box::pin(work), |_| None, None)
    }

    /// Starts one piece of work as `fork` does, that finishes once it has begun: a scope that closes, or an interrupt, waits
    /// for it, no longer than `FINISHES_WITHIN`. For what can't be done again: a token spent whose next isn't kept yet. What
    /// waits its turn before its one step that can't be left asks `Scope::is_closed` there, and leaves it undone.
    pub fn finish<F, T>(&self, name: &str, scope: &Scope, work: F) -> Work<T>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let id = self.register(name, false);
        self.spawn(id, scope, Box::pin(work), |_| None, Some(FINISHES_WITHIN))
    }

    /// Starts one piece of work by name in `scope` once the first screen is shown, in one round. Until then nothing of it
    /// is under way, so what waits for the runtime to settle doesn't wait for the screen; and from the moment it is shown,
    /// it is.
    pub fn after_open<F, T>(&self, name: &str, scope: &Scope, gate: AfterOpen, work: F) -> Work<T>
    where
        F: Future<Output = T> + Send + 'static,
        T: Outcome + Send + 'static,
    {
        self.run(name, scope, move |looping| {
            // Known before its task begins, so there is no moment the opening could go unseen.
            looping.waits_for(&gate);
            async move {
                gate.opened().await;
                looping.has_opened(&gate);
                looping.round(work).await
            }
        })
    }

    /// For tests: what runs, by name, in the order it was started, until it ends.
    pub fn running(&self) -> Vec<WorkInfo> {
        self.shared
            .lock()
            .entries
            .values()
            .map(Entry::info)
            .collect()
    }

    /// For tests: over once nothing the registry knows is in a round, its own and what it forked through `fork`, no loop
    /// has work waiting in a queue it takes from or taken and not yet in its round, and no sleep's end has come. What a
    /// round starts any other way isn't waited for, and the rule against bare tasks keeps there being any.
    pub async fn settled(&self) {
        loop {
            // What was just woken starts its round first.
            tokio::task::yield_now().await;
            let next = {
                let state = self.shared.lock();
                let now = self.shared.clock.now_millis();
                let idle = |entry: &Entry| entry.idle(now);
                if state.entries.values().all(idle) {
                    if !(state.entries.values()).any(|entry| entry.steps_elsewhere()) {
                        return;
                    }
                    // One is between two things it says it does, for no longer than that takes.
                    continue;
                }
                state.changed.clone()
            };
            next.wait().await;
        }
    }

    /// For tests: while the guard is held, each round begins only after `turns` turns of the scheduler, as where other
    /// work keeps the machine busy between what woke a loop and the round it starts; but for one a timer woke, which the
    /// test moves the clock or ticks for. A loop that took its wake through the registry holds it meanwhile, and `settled`
    /// waits for the round; one woken any other way looks idle until its round begins, so a test that settles then reads
    /// too early, every time rather than now and again.
    pub fn late(&self, turns: usize) -> Late {
        let mut state = self.shared.lock();
        let was = std::mem::replace(&mut state.late, turns);
        Late {
            shared: self.shared.clone(),
            was,
        }
    }

    /// For tests: asks each loop of that name for its next round now, cutting its sleep short, and is over once that round
    /// is. It fails as that round failed, or as the loop ended before it; and at once where no loop runs by that name,
    /// work forked once included, which has no round to ask for.
    pub async fn tick(&self, name: &str) -> Result<(), TickError> {
        let told = {
            let mut state = self.shared.lock();
            let all: Vec<&mut Entry> = state
                .entries
                .values_mut()
                .filter(|entry| entry.name == name)
                .collect();
            if all.is_empty() {
                return Err(TickError::NoSuchWork(format!(
                    "No background work is named {name}."
                )));
            }
            if all.iter().all(|entry| !entry.is_loop) {
                return Err(TickError::NoSuchWork(format!(
                    "{name} is work forked once, with no rounds to ask for: settle waits for it to end."
                )));
            }
            let mut told = Vec::new();
            for entry in all.into_iter().filter(|entry| entry.is_loop) {
                // Gathering in a round, it is that round; at work in one, the next; otherwise the next to begin.
                let to = entry.rounds
                    + if entry.busy > 0 && entry.sleeping == 0 {
                        2
                    } else {
                        1
                    };
                let (tell, hear) = oneshot::channel();
                entry.waiting.push((to, tell));
                entry.ticked_to = entry.ticked_to.max(to);
                entry.tick.open();
                told.push((entry.name.clone(), hear));
            }
            told
        };
        for (name, hear) in told {
            match hear.await {
                Ok(told) => told?,
                Err(_) => {
                    return Err(TickError::Ended(format!(
                        "{name} ended before the round a tick asked for was over."
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Work goes as its task ends, however it ends: the round of work forked once ends with it.
struct Gone {
    shared: Arc<Shared>,
    id: u64,
    ended: Ended,
}

impl Drop for Gone {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        let forked_once = state
            .entries
            .get(&self.id)
            .is_some_and(|entry| !entry.is_loop);
        if forked_once {
            state.round_ended(self.id, &self.ended);
        }
        state.gone(self.id, &self.ended);
    }
}

/// What a loop is given: where its rounds are, the sleeps a tick cuts short, and the takes that make a wake its work.
#[derive(Clone)]
pub struct Loop {
    shared: Arc<Shared>,
    id: u64,
}

impl Loop {
    fn begin(&self) {
        let mut state = self.shared.lock();
        let State {
            entries, changed, ..
        } = &mut *state;
        if let Some(entry) = entries.get_mut(&self.id) {
            entry.started = true;
        }
        change(changed);
    }

    /// The clock its sleeps are on.
    pub fn clock(&self) -> &SharedClock {
        &self.shared.clock
    }

    /// One round of the loop's work, run as it is: while it runs, the loop is busy. A tick's round is over as it ends.
    /// Late where a test says, but for a round a timer woke.
    pub async fn round<F, T>(&self, work: F) -> T
    where
        F: Future<Output = T>,
        T: Outcome,
    {
        let late = {
            let state = self.shared.lock();
            match state.entries.get(&self.id) {
                Some(entry) if !entry.timed => state.late,
                _ => 0,
            }
        };
        for _ in 0..late {
            tokio::task::yield_now().await;
        }
        {
            let mut state = self.shared.lock();
            if let Some(entry) = state.entries.get_mut(&self.id) {
                entry.busy += 1;
                entry.holding = false;
                entry.timed = false;
            }
        }
        let mut round = Round {
            shared: &self.shared,
            id: self.id,
            ended: Ended::Interrupted,
        };
        match AssertUnwindSafe(work).catch_unwind().await {
            Ok(done) => {
                round.ended = done.failure().map_or(Ended::Succeeded, Ended::Failed);
                drop(round);
                done
            }
            Err(panic) => {
                round.ended = Ended::Died(panic_said(&*panic));
                drop(round);
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// Sleeps `duration` on the clock, unless a tick is waiting for a round: then it is over at once.
    pub async fn sleep(&self, duration: Duration) {
        self.asleep(|clock| clock.sleep_ending(duration)).await;
    }

    /// Sleeps until it is `at` on the clock, as `sleep` does.
    pub async fn sleep_until(&self, at: i64) {
        self.asleep(|clock| clock.sleep_until(at)).await;
    }

    async fn asleep(&self, begin: impl FnOnce(&dyn Clock) -> (i64, Sleep)) {
        // The tick is read as the sleep begins, never before: the round that spends one makes the next.
        let (tick, sleep, key) = {
            let mut state = self.shared.lock();
            state.sleeps_made += 1;
            let key = state.sleeps_made;
            let (end, sleep) = begin(&*self.shared.clock);
            let State {
                entries, changed, ..
            } = &mut *state;
            let tick = match entries.get_mut(&self.id) {
                Some(entry) => {
                    entry.sleeping += 1;
                    entry.sleeps.push((key, end));
                    let_go(entry, changed);
                    entry.tick.clone()
                }
                None => Arc::default(),
            };
            (tick, sleep, key)
        };
        let mut sleeping = Sleeping {
            shared: &self.shared,
            id: self.id,
            key,
            over: false,
        };
        if !tick.is_open() {
            tokio::select! {
                () = tick.wait() => {}
                () = sleep => {}
            }
        }
        sleeping.over = true;
    }

    /// Sleeps as `sleep` does, waiting out a back-off after a round that failed: meanwhile the loop is settled though a
    /// wake waits in one of its queues, as nothing of it is under way until the back-off is over. A test that wants the
    /// round after it ticks the loop.
    pub async fn rest(&self, duration: Duration) {
        {
            let mut state = self.shared.lock();
            let State {
                entries, changed, ..
            } = &mut *state;
            if let Some(entry) = entries.get_mut(&self.id) {
                entry.resting += 1;
            }
            // Settled from the moment it begins, though a wake waits: said, so `settled` looks again.
            change(changed);
        }
        let _resting = Resting {
            shared: &self.shared,
            id: self.id,
        };
        self.sleep(duration).await;
    }

    /// Waits, inside a round, for what no work of the runtime's brings: an agent's next word, the person's answer in it, a
    /// place among others. Meanwhile the loop is settled though a wake waits in one of its queues, and it is busy again in
    /// the step the wait is over in, so the round it is in ends as one.
    pub async fn outside<F: Future>(&self, waited_for: F) -> F::Output {
        let mut waited_for = pin!(waited_for);
        // What is there already is no wait: the loop is at rest at no moment of it.
        let at_once = poll_fn(|context| Poll::Ready(waited_for.as_mut().poll(context)));
        if let Poll::Ready(given) = at_once.await {
            return given;
        }
        let _outside = Outside::of(&self.shared, self.id);
        waited_for.await
    }

    fn waits_for(&self, gate: &AfterOpen) {
        if let Some(entry) = self.shared.lock().entries.get_mut(&self.id) {
            entry.queues.push(Arc::new(gate.clone()));
        }
    }

    /// The gate's opening is taken: held until its round begins, in the same step the gate is let go of.
    fn has_opened(&self, gate: &AfterOpen) {
        if let Some(entry) = self.shared.lock().entries.get_mut(&self.id) {
            entry.queues.retain(|known| known.key() != gate.key());
            entry.holding = true;
        }
    }

    /// The queue is the loop's from now: what waits in it is its work.
    fn add<T: Send + 'static>(entry: &mut Entry, queue: &Queue<T>) {
        let key = Waiting::key(queue);
        if !entry.queues.iter().any(|known| known.key() == key) {
            entry.queues.push(Arc::new(queue.clone()));
        }
    }

    fn takes<T: Send + 'static>(&self, queue: &Queue<T>) {
        let mut state = self.shared.lock();
        let State {
            entries, changed, ..
        } = &mut *state;
        if let Some(entry) = entries.get_mut(&self.id) {
            Self::add(entry, queue);
            let_go(entry, changed);
        }
    }

    /// Takes one, marking it held in the same step, which nothing runs between: the queue is empty only once the loop
    /// holds what it held.
    async fn take_one<T: Send + 'static>(&self, queue: &Queue<T>) -> Result<T, Closed> {
        loop {
            {
                let mut state = self.shared.lock();
                match queue.try_take() {
                    Taken::One(one) => {
                        if let Some(entry) = state.entries.get_mut(&self.id) {
                            entry.holding = true;
                            entry.timed = false;
                        }
                        return Ok(one);
                    }
                    Taken::Closed => return Err(Closed),
                    Taken::Empty => {}
                }
            }
            queue.ready().await;
        }
    }

    /// Takes the next of what is offered to a queue the loop takes its work from, waiting until there is one. From its
    /// first take the queue is the loop's: while anything waits in it, or what was taken hasn't begun its round, the loop
    /// isn't settled, however the scheduler runs it between its rounds.
    pub async fn take<T: Send + 'static>(&self, queue: &Queue<T>) -> Result<T, Closed> {
        self.takes(queue);
        self.take_one(queue).await
    }

    /// Takes as `take` does, or is over with nothing once `within` has gone by, a sleep a tick cuts short.
    pub async fn take_within<T: Send + 'static>(
        &self,
        queue: &Queue<T>,
        within: Duration,
    ) -> Result<Option<T>, Closed> {
        self.takes(queue);
        tokio::select! {
            biased;
            taken = self.take_one(queue) => taken.map(Some),
            () = self.sleep(within) => Ok(None),
        }
    }

    /// Waits for the record to grow: takes the wake the ledger offers the feed it gave the loop, as `take` takes from a
    /// queue, so from the moment what grew it is committed, the loop isn't settled until the round it starts is over, or
    /// it waits again without one.
    pub async fn listen(&self, feed: &Queue<()>) -> Result<(), Closed> {
        self.take(feed).await
    }

    /// Handles each event offered to the queue the loop hears them in, in a round of its own, one at a time in the order
    /// they came, for as long as the loop runs: each taken as `take` takes, so from the moment one is offered, the loop
    /// isn't settled until it is handled. A round that fails ends it with what that round gave back; a queue shut down
    /// ends it with none.
    pub async fn stream<T, F, Fut, R>(&self, events: &Queue<T>, mut each: F) -> Option<R>
    where
        T: Send + 'static,
        F: FnMut(T) -> Fut,
        Fut: Future<Output = R>,
        R: Outcome,
    {
        loop {
            let Ok(event) = self.take(events).await else {
                return None;
            };
            let done = self.round(each(event)).await;
            if done.failure().is_some() {
                return Some(done);
            }
        }
    }

    /// Makes a queue the loop's before it first takes from it, as for one whose first round comes first: what is offered
    /// to it meanwhile is the loop's work already, though the loop takes it only once that round is over.
    pub fn claim<T: Send + 'static>(&self, queue: &Queue<T>) {
        let mut state = self.shared.lock();
        if let Some(entry) = state.entries.get_mut(&self.id) {
            Self::add(entry, queue);
        }
    }
}

/// A round under way: ended as it ends, interrupted where it is dropped before.
struct Round<'a> {
    shared: &'a Shared,
    id: u64,
    ended: Ended,
}

impl Drop for Round<'_> {
    fn drop(&mut self) {
        self.shared.lock().round_ended(self.id, &self.ended);
    }
}

/// A sleep under way: its end said as it ends, however it ends.
struct Sleeping<'a> {
    shared: &'a Shared,
    id: u64,
    key: u64,
    over: bool,
}

impl Drop for Sleeping<'_> {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        let State {
            entries, changed, ..
        } = &mut *state;
        if let Some(entry) = entries.get_mut(&self.id) {
            entry.sleeping = entry.sleeping.saturating_sub(1);
            entry.sleeps.retain(|(key, _)| *key != self.key);
            if self.over && entry.busy == 0 {
                entry.timed = true;
            }
        }
        // A sleep whose end had come was under way: said, so `settled` looks again.
        change(changed);
    }
}

/// A back-off under way.
struct Resting<'a> {
    shared: &'a Shared,
    id: u64,
}

impl Drop for Resting<'_> {
    fn drop(&mut self) {
        if let Some(entry) = self.shared.lock().entries.get_mut(&self.id) {
            entry.resting = entry.resting.saturating_sub(1);
        }
    }
}

/// A wait for what is outside the runtime, in a round of a loop's.
struct Outside<'a> {
    shared: &'a Shared,
    id: u64,
    /// Whether the round counted as under way as it began: only then does it again once this is over.
    held: bool,
}

impl<'a> Outside<'a> {
    fn of(shared: &'a Shared, id: u64) -> Self {
        let mut state = shared.lock();
        let State {
            entries, changed, ..
        } = &mut *state;
        let held = entries.get_mut(&id).is_some_and(|entry| {
            entry.resting += 1;
            let held = entry.busy > 0;
            entry.busy = entry.busy.saturating_sub(1);
            held
        });
        change(changed);
        Self { shared, id, held }
    }
}

impl Drop for Outside<'_> {
    fn drop(&mut self) {
        if let Some(entry) = self.shared.lock().entries.get_mut(&self.id) {
            entry.resting = entry.resting.saturating_sub(1);
            entry.busy += u32::from(self.held);
        }
    }
}
