//! Bringing a worker to its workspace's release: asked, told between its runs, or whatever runs there where the person says so,
//! and how it went, by worker (`dispatch` and its like, packages/worker-protocol/src/agentRuns/agentRuns.ts). An update outlives
//! the worker's streams: one a run, and the restart an update makes.

use std::time::Duration;

use tokio::time::Instant;

use crate::protocol::wire::{self, agent_home_frame};
use crate::runs::pool::{Pool, Shared};
use crate::runs::state::{Failure, State};

/// Asked of a worker that can't be asked: one set up by hand, or from before workers could be.
pub const UPDATE_UNSUPPORTED: &str =
    "This worker can’t be asked to update: update it the way it was set up.";
const UPDATE_LOST: &str = "It began updating and hasn’t come back since.";
const MOST_MESSAGE: usize = 512;

/// How a worker's update is timed on its workspace.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// How long one told to update has to come back on its new release before it counts as failed.
    pub returns: Duration,
    /// How long one that ended stays said: done or nothing newer for a short while, failed longer.
    pub shown: Duration,
    pub failed_shown: Duration,
    /// How soon one that said it waits for its own work is asked again on the same stream, doubling up to the last.
    pub retry: Duration,
    pub longest_retry: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            returns: Duration::from_mins(15),
            shown: Duration::from_mins(2),
            failed_shown: Duration::from_hours(1),
            retry: Duration::from_mins(1),
            longest_retry: Duration::from_mins(15),
        }
    }
}

/// Where a worker's update stands on its workspace. Asked or waiting, it takes no new task: it updates before its next, unless the
/// person says to update anyway.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    /// Until the worker is between runs and the workspace holds it for no task, or connects.
    Asked,
    /// Told to the worker: it can't be taken back then.
    Started,
    /// The worker said something of its own runs: asked again soon, on the same stream.
    Waiting,
    /// On a new release.
    Done(String),
    /// On the one named already.
    Current(Option<String>),
    Failed(String),
}

impl UpdateState {
    /// Asked for, and not told yet, or told and waited for: it can wait on a task's open folder. Once started, it takes no work.
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Asked | Self::Waiting)
    }

    pub(crate) fn is_under_way(&self) -> bool {
        self.is_pending() || *self == Self::Started
    }
}

pub(crate) struct Update {
    pub state: UpdateState,
    /// What it ran when asked, to tell its new release by.
    pub from: Option<String>,
    /// When it last moved.
    at: Instant,
    /// How many times it said it waits.
    waits: u32,
    /// Its folder was let go of for it.
    pub released: bool,
    /// Which asking again is meant, so one put off is let go.
    retry: u64,
}

impl State {
    pub(crate) fn set_update(&mut self, worker_id: &str, state: UpdateState) {
        let before = self.updates.remove(worker_id);
        let update = Update {
            state,
            from: before.as_ref().and_then(|update| update.from.clone()),
            at: Instant::now(),
            waits: before.as_ref().map_or(0, |update| update.waits),
            released: false,
            retry: before.map_or(0, |update| update.retry),
        };
        self.updates.insert(worker_id.to_owned(), update);
    }

    pub(crate) fn ask_update(&mut self, worker_id: &str, from: Option<String>) {
        let update = Update {
            state: UpdateState::Asked,
            from,
            at: Instant::now(),
            waits: 0,
            released: false,
            retry: 0,
        };
        self.updates.insert(worker_id.to_owned(), update);
    }

    fn stop_retry(&mut self, worker_id: &str) {
        if let Some(update) = self.updates.get_mut(worker_id) {
            update.retry += 1;
        }
    }

    /// An update asked of a worker connected now, not yet told, or one it said it waits for: it updates before its next task, so
    /// no new task starts there until it has updated, failed, or the person took it back.
    pub(crate) fn awaits_update(&self, worker_id: &str) -> bool {
        let update = self.updates.get(worker_id);
        update.is_some_and(|update| update.state.is_pending())
            && self
                .latest_said(worker_id)
                .is_some_and(|said| said.updates_on_request)
    }

    /// Tells a worker asked to update, where it can be told now; else it's told as soon as it can be: its next stream, a stream of
    /// it freed, its workspace's hold lifted, or on retry.
    pub(crate) fn dispatch(&mut self, on: &Shared, worker_id: &str) {
        let update = self.updates.get(worker_id);
        // The stream carrying an update may close just after its replacement said hello. Ask again on the free stream only once the
        // old one no longer owns the update.
        if self.updating.contains(worker_id)
            || !update.is_some_and(|update| update.state.is_under_way())
        {
            return;
        }
        let asked = self.anyway.contains(worker_id);
        // Anyway: on the stream of it that waits for work, whatever runs on its others. Where none waits, the next is told.
        if (asked || !self.holds_any(worker_id))
            && let Some(free) = self.free_of(worker_id)
        {
            self.tell_update(on, free, asked);
        }
    }

    fn tell_update(&mut self, on: &Shared, id: u64, asked: bool) {
        let Some(stream) = self.streams.get(&id) else {
            return;
        };
        let worker_id = stream.worker_id.clone();
        let said = self.said_of(stream);
        if !said.updates_on_request {
            return;
        }
        // Between runs, unless the person said to update anyway, to a worker whose updater can: then whatever runs there stops. An
        // older one's waits for its runs all the same.
        let now = asked && said.takes_named_release;
        if !now && (self.holds_any(&worker_id) || on.is_held(&worker_id)) {
            return;
        }
        self.updating.insert(worker_id.clone());
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.updating = true;
        }
        self.anyway.remove(&worker_id);
        self.stop_retry(&worker_id);
        // Told now: started, from the workspace's side, and no longer the person's to take back.
        self.set_update(&worker_id, UpdateState::Started);
        let update = wire::AgentWorkerUpdate {
            release: on.release.clone().unwrap_or_default(),
            anyway: now,
        };
        self.say(id, agent_home_frame::Payload::Update(update));
    }

    /// Takes how a worker says its update went, on the stream it was told on.
    pub(crate) fn updated(
        &mut self,
        on: &Shared,
        id: u64,
        said: &wire::AgentWorkerUpdateState,
    ) -> Result<(), Failure> {
        use wire::AgentWorkerUpdateOutcome as Outcome;
        let stream = self.streams.get_mut(&id).filter(|stream| stream.updating);
        let Some(stream) = stream else {
            let why = "The worker said how an update went that wasn’t asked for.";
            return Err(Failure::out_of_turn(why));
        };
        if said.version.encode_utf16().count() > 64 {
            let why = "The worker sent an invalid update version.";
            return Err(Failure::invalid(why));
        }
        let worker_id = stream.worker_id.clone();
        let state = match Outcome::try_from(said.outcome) {
            Ok(Outcome::Started) => {
                self.set_update(&worker_id, UpdateState::Started);
                return Ok(());
            }
            Ok(Outcome::Current) => {
                let version = Some(said.version.clone());
                UpdateState::Current(version.filter(|version| !version.is_empty()))
            }
            Ok(Outcome::Waiting) => UpdateState::Waiting,
            Ok(Outcome::Failed) => {
                let words = althar_kit::js::trim(&said.message);
                let words = althar_kit::js::slice_to(words, MOST_MESSAGE);
                UpdateState::Failed(match words.as_str() {
                    "" => "Its updater stopped without saying why.".to_owned(),
                    _ => words,
                })
            }
            _ => {
                let why = "The worker sent an invalid update outcome.";
                return Err(Failure::invalid(why));
            }
        };
        stream.updating = false;
        self.updating.remove(&worker_id);
        let waits = state == UpdateState::Waiting;
        self.set_update(&worker_id, state);
        if waits {
            // Something of its own runs: asked again here before long, sooner the first times, and on any new stream.
            self.ask_again(on, &worker_id);
        }
        // The update may have used the only available stream. A kept folder needs no further hello.
        self.offer_owed(on, &worker_id)?;
        self.wake(&worker_id);
        Ok(())
    }

    fn ask_again(&mut self, on: &Shared, worker_id: &str) {
        let Some(update) = self.updates.get_mut(worker_id) else {
            return;
        };
        let wait = on
            .timing
            .retry
            .saturating_mul(1_u32.checked_shl(update.waits).unwrap_or(u32::MAX));
        update.waits += 1;
        update.retry += 1;
        let (retry, worker_id) = (update.retry, worker_id.to_owned());
        let wait = wait.min(on.timing.longest_retry);
        self.later(move |pool| {
            pool.in_a_while("asking a worker to update again", wait, move |pool| {
                pool.with(|state, on| {
                    let update = state.updates.get(&worker_id);
                    if update.is_some_and(|update| update.retry == retry) {
                        state.dispatch(on, &worker_id);
                    }
                });
            });
        });
    }
}

impl Pool {
    /// Asks a worker to update now: at once where it is connected and idle, else as soon as it is. False for one connected that
    /// can't be asked. `now` is anyway: told on its next stream, or now where it's connected, whatever runs there.
    pub fn update(&self, worker_id: &str, now: bool) -> bool {
        self.with(|state, on| {
            let said = state.latest_said(worker_id);
            if said.is_some_and(|said| !said.updates_on_request) {
                return false;
            }
            let release = said.and_then(|said| said.release.clone());
            let before = state.updates.get(worker_id);
            let is_under_way = before.is_some_and(|update| update.state.is_under_way());
            let is_started = before.is_some_and(|update| update.state == UpdateState::Started);
            if !is_under_way {
                state.ask_update(worker_id, release);
            }
            if now && !is_started {
                state.anyway.insert(worker_id.to_owned());
            }
            // Asked again while it waits: now, not at its retry.
            state.stop_retry(worker_id);
            state.dispatch(on, worker_id);
            true
        })
    }

    /// Tells a worker asked to update, now that its workspace holds it no longer, where it can be told.
    pub fn retry_update(&self, worker_id: &str) {
        self.with(|state, on| state.dispatch(on, worker_id));
    }

    /// Takes back an update asked for that the worker hasn't been told of yet: whether there was one.
    pub fn cancel_update(&self, worker_id: &str) -> bool {
        self.with(|state, _| {
            let update = state.updates.get(worker_id);
            let is_pending = update.is_some_and(|update| update.state.is_pending());
            if is_pending {
                state.anyway.remove(worker_id);
                state.updates.remove(worker_id);
            }
            is_pending
        })
    }

    /// Where a worker's update stands, where one was asked for: one that ended is said for a while, then forgotten; one that began
    /// and never came back on a new release, failed.
    pub fn update_of(&self, worker_id: &str) -> Option<UpdateState> {
        self.with(|state, on| {
            let is_connected = state.latest_of(worker_id).is_some();
            let update = state.updates.get(worker_id)?;
            let age = update.at.elapsed();
            let shown = match &update.state {
                UpdateState::Started if age > on.timing.returns && !is_connected => {
                    let lost = UpdateState::Failed(UPDATE_LOST.to_owned());
                    state.set_update(worker_id, lost.clone());
                    return Some(lost);
                }
                // Asked of one connected now and not told: something runs there, or its workspace readies a task there, and it is
                // told once that's over. It waits; nothing is being got yet.
                UpdateState::Asked if is_connected => return Some(UpdateState::Waiting),
                UpdateState::Failed(_) => on.timing.failed_shown,
                UpdateState::Done(_) | UpdateState::Current(_) => on.timing.shown,
                other => return Some(other.clone()),
            };
            if age > shown {
                state.updates.remove(worker_id);
                return None;
            }
            Some(update.state.clone())
        })
    }
}
