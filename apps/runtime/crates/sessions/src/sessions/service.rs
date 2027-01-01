//! The sessions as the rest of the runtime has them.

use std::sync::{Arc, Weak};
use std::time::Duration;

use althar_agents::connection::{PermissionDecision, PermissionRequest};
use althar_kit::background::{Exit, Loop, Over, Scope};
use althar_kit::errors::ErrorCode;
use althar_record::{Cause, Envelope};
use althar_rt_place::policy::questions::Questions;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::{ActError, Lane};
use futures_util::future::{join, join_all};

use super::calls::Calls;
use super::errors::{STOPPED_STARTING, SessionError, SessionFailed, panicked_starting};
use super::keeping::Keeper;
use super::recovering::Recovery;
use super::running::{Held, Running, StopReason, StopRequest, Summary};
use super::sending::{Accepted, Message};
use super::starting::{Asked, Starts};
use super::worker_waits::WAITS;
use super::{Core, Parts};
use crate::input::batches::InputBatches;
use crate::lead_choice::LeadChoice;
use crate::never_started::NeverStarted;
use crate::stand_in::StandIn;
use crate::state::thread::ThreadContext;
use crate::turns::steering::Steering;

/// How long quitting waits for a session to end and be recorded, before the runtime goes all the same.
const QUIT_WITHIN: Duration = Duration::from_secs(15);

/// How often a thread's agent is looked at while something waits for it to be done.
const IDLE_EVERY: Duration = Duration::from_millis(250);

/// A start the person asked for that failed.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct NotStarted {
    pub error: SessionError,
    /// Its session was recorded: the thread says already that it didn't start.
    pub said: bool,
}

/// The sessions, by thread. Cloning it shares it.
#[derive(Clone)]
pub struct Sessions(pub(super) Arc<Core>);

impl Sessions {
    /// The sessions of a launch: what an undo cut short left is put right first, and what waited in their threads is read
    /// before a caller can add to it.
    pub async fn open(parts: Parts) -> Result<Self, ActError> {
        let instance = parts.launch.instance.clone();
        let keeper = Keeper {
            system_id: instance.system_id.clone(),
            device_id: instance.device_id.clone(),
            launch_id: parts.launch.id.clone(),
        };
        let recovery = parts.reads.run(Lane::Interactive, Recovery::read).await?;
        let steering = Steering {
            ledger: parts.ledger.clone(),
            reads: parts.reads.clone(),
            files: parts.files.clone(),
            clock: parts.background.clock().clone(),
            system_id: instance.system_id.clone(),
        };
        let core = Arc::new_cyclic(|this: &Weak<Core>| {
            let bursts = parts.scope.child();
            let of = this.clone();
            let batches =
                InputBatches::new(parts.background.clone(), bursts, move |thread: String| {
                    let of = of.clone();
                    async move {
                        if let Some(core) = of.upgrade() {
                            core.burst_over(&thread).await;
                        }
                    }
                });
            let this = this.clone();
            let never_started = NeverStarted {
                background: parts.background.clone(),
                scope: Arc::new(parts.scope.child()),
                ledger: parts.ledger.clone(),
                reserve: parts.reserve.clone(),
                system_id: instance.system_id.clone(),
                holds: Arc::new(move |thread| {
                    let on = this.upgrade()?.on(thread)?;
                    Some(on.session_id.clone())
                }),
            };
            Core {
                instance,
                keeper,
                running: Default::default(),
                locks: Default::default(),
                calls: Calls::default(),
                handings: Default::default(),
                closing: Arc::new(Scope::new()),
                never_started,
                retired: Default::default(),
                batches,
                steering,
                undoing: Default::default(),
                recovery,
                parts,
            }
        });
        core.recover_undos().await?;
        core.looks_at_rest();
        Ok(Self(core))
    }

    /// Carries on what waited as the launch before ended, once.
    pub fn recover_queued(&self) {
        self.0.recover_queued();
    }

    /// Whether the agent on a thread is still at work, though its turn may have ended; none where no session runs on it.
    pub fn is_busy(&self, thread_id: &str) -> Option<bool> {
        let running = self.0.on(thread_id)?;
        Some(running.is_busy(self.0.now(), &self.0.times))
    }

    /// Waits until the agent on a thread is done, up to `within`: whether it is; none where no session runs on it.
    pub async fn until_idle(&self, thread_id: &str, within: Duration) -> Option<bool> {
        let clock = self.0.background.clock();
        let began = clock.now_millis();
        let within = i64::try_from(within.as_millis()).unwrap_or(i64::MAX);
        loop {
            match self.is_busy(thread_id)? {
                false => return Some(true),
                true if clock.now_millis() - began >= within => return Some(false),
                true => clock.sleep(IDLE_EVERY).await,
            }
        }
    }

    /// The session running on a thread.
    pub fn on(&self, thread_id: &str) -> Option<Arc<Running>> {
        self.0.on(thread_id)
    }

    /// Asks leave for a command Althar would run for the agent on a thread, under the rules its own go by, as `call` names it:
    /// none where no session runs there, or its request went with it.
    pub async fn ask_permission(
        &self,
        thread_id: &str,
        call: String,
        command: &str,
    ) -> Option<PermissionDecision> {
        let running = self.on(thread_id)?;
        let request = PermissionRequest::for_command(&running.session_id, call, command);
        (self.0.permissions)
            .decide(running.request.clone(), request)
            .await
    }

    /// What agents ask the person.
    pub fn questions(&self) -> &Questions {
        &self.0.questions
    }

    /// Accepts a message, once: its place in its thread's line. By work of its own, so a caller that gives up never leaves one
    /// accepted with nothing told of it.
    pub async fn send(&self, message: Message) -> Result<Accepted, ActError> {
        let core = self.0.clone();
        let sending = Cause::carried(async move { core.send(message).await });
        let sending = self
            .0
            .background
            .fork("Sessions.send", &self.0.closing, sending);
        let closed = || Err(ErrorCode::NoSession.into());
        sending.join().await.done().unwrap_or_else(closed)
    }

    /// Accepts what `preparing` makes ready on a thread, in the order it was asked for, its burst held open meanwhile.
    pub async fn accepting<F: Future>(&self, thread_id: &str, preparing: F) -> F::Output {
        self.0.batches.accepting(thread_id, preparing).await
    }

    /// Starts an agent on a thread and tells it something, as `telling` does, no turn starting before it is over: its first
    /// would go on its brief alone, without what it is told.
    pub async fn starting_told<F: Future>(&self, thread_id: &str, telling: F) -> F::Output {
        self.0.batches.starting(thread_id, telling).await
    }

    /// Takes a message back, by its thread's item, while it waits.
    pub async fn take_back(&self, envelope: Envelope, item_id: &str) -> Result<(), ActError> {
        self.0.take_back(envelope, item_id).await
    }

    /// What Althar said to a thread that waits starts no turn of its own any more. How many there were.
    pub async fn note_queued(&self, thread_id: &str) -> Result<usize, ActError> {
        self.0.note_queued(thread_id).await
    }

    /// Asks the agent on a thread to compact its context.
    pub async fn compact(&self, envelope: Envelope, thread_id: &str) -> Result<(), ActError> {
        self.0.compact(envelope, thread_id).await
    }

    /// Stops the turn running on a thread, if one is.
    pub async fn interrupt(
        &self,
        thread_id: &str,
        by: Option<TurnStopper>,
        background: bool,
    ) -> Result<(), ActError> {
        self.0.interrupt(thread_id, by, background).await
    }

    /// Pauses the goal a thread works toward, as the person stops it.
    pub async fn pause_goal(&self, thread_id: &str) {
        self.0.pauses_goal(thread_id).await;
    }

    /// Has a thread's deliveries look at what waits again, as when a place may be free, or its service answers: one held for
    /// that goes on.
    pub fn wake(&self, thread_id: &str) {
        if let Some(running) = self.0.on(thread_id) {
            {
                let mut now = running.now();
                now.held = now.held.filter(|held| *held != Held::Transient);
            }
            running.wake.offer(());
        }
    }

    /// An agent turned on or off: what waits for one that was off is looked at again.
    pub fn agent_turned(&self, agent_id: &str) {
        for running in self.all() {
            if running.agent.id == agent_id {
                running.wake.offer(());
            }
        }
    }

    /// The session on a thread, as it stands now.
    pub fn summary(&self, thread_id: &str) -> Option<Summary> {
        Some(self.0.on(thread_id)?.summary())
    }

    /// Who takes a thread over, while a fresh session does.
    pub fn handing_over(&self, thread_id: &str) -> Option<LeadChoice> {
        self.0.handing_over(thread_id)
    }

    /// Every session running.
    pub fn all(&self) -> Vec<Arc<Running>> {
        self.0.running().values().cloned().collect()
    }

    /// Starts a session on a thread: its id. By work of its own, so a caller that gives up never leaves it half started.
    pub async fn start(&self, asked: Asked) -> Result<String, NotStarted> {
        self.start_standing_in(asked, None).await
    }

    /// The same, of one that leads only until the lead it stands in for is back.
    pub async fn start_standing_in(
        &self,
        asked: Asked,
        stands_in: Option<StandIn>,
    ) -> Result<String, NotStarted> {
        let agent_id = asked.agent_id.clone();
        // Asked for here: a stop that comes before its work has begun calls it off too.
        let (call, since) = self.0.calls.asked(&asked.thread_id);
        let starts = Starts {
            asked,
            since,
            stands_in,
            ..Starts::default()
        };
        let (core, recorded) = (self.0.clone(), starts.recorded.clone());
        let starting = Cause::carried(async move {
            let _call = call;
            core.start(starts).await
        });
        let starting = self
            .0
            .background
            .fork("Sessions.start", &self.0.closing, starting);
        let started = match starting.join().await {
            Exit::Done(started) => started,
            // Cut off as the runtime closes.
            Exit::Interrupted => Err(SessionFailed::stopped(&agent_id, STOPPED_STARTING).into()),
            Exit::Panicked(said) => Err(panicked_starting(&agent_id, &said).into()),
        };
        started.map_err(|error| NotStarted {
            error,
            said: recorded.is_open(),
        })
    }

    /// The person's own start, answered without waiting for a worker another run holds: with its session's id once that is
    /// recorded, or none in it once it waits for its worker, the thread saying for whom; it goes on behind. One that fails
    /// before it made a session is said in the thread, in `words`, so what waits for it shows as unsent and Try again starts
    /// it so again; and is the answer, where none was given yet.
    pub async fn start_aside(
        &self,
        asked: Asked,
        words: impl FnOnce(&SessionError) -> String + Send + 'static,
    ) -> Result<String, SessionError> {
        let agent_id = asked.agent_id.clone();
        let (call, since) = self.0.calls.asked(&asked.thread_id);
        let starts = Starts {
            asked: asked.clone(),
            since,
            ..Starts::default()
        };
        let on_worker = self.0.is_on_worker(&asked.thread_id).await?;
        let (core, aside) = (self.0.clone(), starts.clone());
        // On a worker, it is answered from the moment it waits or its session is there: what follows is Althar's own.
        let answered = aside.clone();
        let still =
            move || !on_worker || !(answered.recorded.is_open() || answered.waiting.is_open());
        let starting = |looping: Loop| {
            let starts = Starts {
                looping: Some(looping.clone()),
                ..starts
            };
            Cause::carried_while(still, async move {
                let _call = call;
                looping.round(core.starts_aside(&starts, words)).await
            })
        };
        let starting = (self.0.background).run("Sessions.startAside", &self.0.closing, starting);
        let started = async {
            match starting.join().await {
                Exit::Done(started) => started,
                // Cut off as the runtime closes.
                Exit::Interrupted => {
                    Err(SessionFailed::stopped(&agent_id, STOPPED_STARTING).into())
                }
                Exit::Panicked(said) => Err(panicked_starting(&agent_id, &said).into()),
            }
        };
        if !on_worker {
            return started.await;
        }
        tokio::select! {
            biased;
            started = started => started,
            () = aside.recorded.wait() => Ok(aside.made.get().cloned().unwrap_or_default()),
            () = aside.waiting.wait() => Ok(WAITS.to_owned()),
        }
    }

    /// The project's code host moved, as Althar saw: its coordinator's copies are made fresh again.
    pub fn host_moved(&self, project_id: &str) {
        let here = self.0.running().values().any(|running| {
            matches!(running.thread, ThreadContext::Coordinator(_))
                && running.project_id() == project_id
        });
        self.0.copies.host_moved(project_id, here);
    }

    /// Starts the agent last on a thread again; false where none ever was.
    pub async fn start_last(&self, thread_id: &str) -> Result<bool, SessionError> {
        let (core, thread) = (self.0.clone(), thread_id.to_owned());
        let (call, since) = self.0.calls.asked(thread_id);
        let starting = Cause::carried(async move {
            let _call = call;
            core.start_last(&thread, None, None, false, since).await
        });
        let starting = self
            .0
            .background
            .fork("Sessions.startLast", &self.0.closing, starting);
        match starting.join().await {
            Exit::Done(started) => started,
            Exit::Interrupted => Ok(false),
            Exit::Panicked(said) => Err(panicked_starting("", &said).into()),
        }
    }

    /// Lets go of a session at rest, as one whose worker is waited for or a helper's: whether it went. What is said to it next
    /// starts it again. By work of its own, so a caller that gives up never leaves it half stopped.
    pub async fn retire_idle(&self, thread_id: &str, session_id: &str) -> bool {
        let (core, thread, session) = (self.0.clone(), thread_id.to_owned(), session_id.to_owned());
        let retiring = async move {
            let retired = core.retires_idle(&thread, &session).await;
            retired.unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not let an idle session go");
                false
            })
        };
        let work = self
            .0
            .background
            .fork("Sessions.retireIdle", &self.0.closing, retiring);
        matches!(work.join().await, Exit::Done(true))
    }

    /// The person's start that failed before its session was recorded, as where the model asked for isn't offered: said in the
    /// thread, in `words`.
    pub async fn say_unstarted(&self, asked: &Asked, words: String) {
        self.0.say_unstarted(asked, words).await;
    }

    /// The person's stop of a thread: of its agent (`stop_agent`), and of the goal it works toward, which no launch carries on
    /// until they resume it. `by`, who stops it.
    pub async fn stop(&self, thread_id: &str, by: TurnStopper) -> Result<(), ActError> {
        self.stops(thread_id, Some(by), true).await
    }

    /// Stops the session on a thread, or the one starting there: a start under way is called off, however far it got, and stops
    /// what it started itself, so this doesn't wait for it. Its goal stands. `by`, who stops it: none, where Althar does for
    /// work of its own.
    pub async fn stop_agent(
        &self,
        thread_id: &str,
        by: Option<TurnStopper>,
    ) -> Result<(), ActError> {
        self.stops(thread_id, by, false).await
    }

    async fn stops(
        &self,
        thread_id: &str,
        by: Option<TurnStopper>,
        with_goal: bool,
    ) -> Result<(), ActError> {
        let core = &self.0;
        let stopped = core.calls.stop(thread_id, by);
        // A stop also cancels a launch's recovery that hasn't taken the thread's lock yet.
        core.recovery.forget(thread_id);
        // What is said from here is said after the stop, though the session has yet to hear of it.
        let on = core.on(thread_id);
        if let Some(running) = &on {
            running.now().leaving = true;
        }
        let held = core.call_off_held(thread_id).await;
        let held = held.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not call off a start waiting for its worker");
            false
        });
        let (stopping, thread) = (core.clone(), thread_id.to_owned());
        let stop = async move {
            if with_goal {
                stopping.pauses_goal(&thread).await;
            }
            stopping.keep_stopped(&thread).await;
            if stopped.holds {
                return true;
            }
            let stop = async {
                let Some(running) = stopping.on(&thread) else {
                    // One it was asked of that another stop, or its own end, was over with first is stopped all the same.
                    return on.is_some();
                };
                stopping
                    .stop_running(&running, StopRequest::Completed(StopReason::Stopped(by)))
                    .await;
                true
            };
            stopping.locks.with_lock(&thread, stop).await || held
        };
        let stop = core.background.fork("Sessions.stop", &core.closing, stop);
        match stop.join().await.done() {
            Some(false) if !stopped.called_off => Err(ErrorCode::NoSession.into()),
            _ => Ok(()),
        }
    }

    /// Stops every session as quitting does, the way `stop` does: each start is called off, each turn ends, each process
    /// stops, and all of it is recorded, for the next launch to carry on. Nothing starts from here on. Only once the scope of what
    /// stands on the sessions is over: anything there still would take their stop for an end of theirs, and act on it.
    pub async fn stop_all(&self, _what_stands_on_them: Over) {
        let core = &self.0;
        core.reserve.leaving();
        let quit = async {
            let starting = core.calls.close();
            let shutdown = || StopRequest::Completed(StopReason::Shutdown);
            let running = self.all();
            let running = running.iter().map(|on| core.stop_running(on, shutdown()));
            // Whatever holds a thread's lock lets go of it once it is called off, however long that takes it: what runs is
            // stopped beside the wait, and what a start handed its thread meanwhile once it lets go.
            let starting = starting.iter().map(|thread| async move {
                core.locks.with_lock(thread, async {}).await;
                if let Some(running) = core.on(thread) {
                    core.stop_running(&running, shutdown()).await;
                }
            });
            join(join_all(running), join_all(starting)).await;
        };
        // The computer's time, whatever clock the sessions go by: quitting never waits on an agent for ever.
        if tokio::time::timeout(QUIT_WITHIN, quit).await.is_err() {
            tracing::warn!("Quit before every session had ended");
        }
        core.closing.close().await;
        core.connector.close().await;
    }
}
