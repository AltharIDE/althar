//! The sessions as the rest of the runtime has them.

use std::sync::{Arc, Weak};
use std::time::Duration;

use althar_kit::background::Scope;
use althar_kit::errors::ErrorCode;
use althar_record::Envelope;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, content};
use futures_util::future::join_all;

use super::calls::Calls;
use super::errors::{STOPPED_STARTING, SessionError, SessionFailed};
use super::keeping::Keeper;
use super::recovering::Recovery;
use super::running::{Running, StopReason, StopRequest};
use super::sending::{Accepted, Message};
use super::starting::{Asked, Starts};
use super::{Core, Parts};
use crate::input::batches::InputBatches;
use crate::never_started::NeverStarted;
use crate::turns::steering::Steering;

/// How long quitting waits for a session to end and be recorded, before the runtime goes all the same.
const QUIT_WITHIN: Duration = Duration::from_secs(15);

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
                closing: Scope::new(),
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
        Ok(Self(core))
    }

    /// Carries on what waited as the launch before ended, once.
    pub fn recover_queued(&self) {
        self.0.recover_queued();
    }

    /// The session running on a thread.
    pub fn on(&self, thread_id: &str) -> Option<Arc<Running>> {
        self.0.on(thread_id)
    }

    /// Accepts a message, once: its place in its thread's line. By work of its own, so a caller that gives up never leaves one
    /// accepted with nothing told of it.
    pub async fn send(&self, message: Message) -> Result<Accepted, ActError> {
        let core = self.0.clone();
        let sending = async move { core.send(message).await };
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

    /// Has a thread's deliveries look at what waits again, as when a place may be free.
    pub fn wake(&self, thread_id: &str) {
        if let Some(running) = self.0.on(thread_id) {
            running.wake.offer(());
        }
    }

    /// Every session running.
    pub fn all(&self) -> Vec<Arc<Running>> {
        self.0.running().values().cloned().collect()
    }

    /// Starts a session on a thread: its id. By work of its own, so a caller that gives up never leaves it half started.
    pub async fn start(&self, asked: Asked) -> Result<String, NotStarted> {
        let agent_id = asked.agent_id.clone();
        let starts = Starts {
            asked,
            ..Starts::default()
        };
        let (core, recorded) = (self.0.clone(), starts.recorded.clone());
        let starting = async move { core.start(starts).await };
        let starting = self
            .0
            .background
            .fork("Sessions.start", &self.0.closing, starting);
        let started = starting.join().await.done();
        let stopped = || Err(SessionFailed::stopped(&agent_id, STOPPED_STARTING).into());
        started.unwrap_or_else(stopped).map_err(|error| NotStarted {
            error,
            said: recorded.is_open(),
        })
    }

    /// Starts the agent last on a thread again; false where none ever was.
    pub async fn start_last(&self, thread_id: &str) -> Result<bool, SessionError> {
        let (core, thread) = (self.0.clone(), thread_id.to_owned());
        let starting = async move { core.start_last(&thread, None, None).await };
        let starting = self
            .0
            .background
            .fork("Sessions.startLast", &self.0.closing, starting);
        starting.join().await.done().unwrap_or(Ok(false))
    }

    /// The person's start that failed before its session was recorded, as where the model asked for isn't offered: said in the
    /// thread, in `words`, as a start that failed, with what it was started on, so what waits for it shows as unsent and Try
    /// again starts it so again.
    pub async fn say_unstarted(&self, asked: &Asked, words: String) {
        let agent = self.0.agents.agent(&asked.agent_id);
        let name = agent.map_or_else(|_| asked.agent_id.clone(), |agent| agent.name.clone());
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "error",
            "title" => format!("{name} couldn't start."),
            "description" if (!words.is_empty()).then_some(words),
            "startFailed" => althar_record::fields! {
                "agentId" => asked.agent_id.clone(),
                "model" => asked.model.clone(),
                "effort" => asked.effort.clone(),
            },
        };
        let thread = asked.thread_id.clone();
        let kept = self.0.ledger.write(None, move |writing| {
            let project: Option<String> = writing.read(|connection| {
                let project = "SELECT project_id FROM threads WHERE id = ?1";
                Ok::<_, ActError>(first(connection, project, [&thread], |row| row.get(0))?)
            })?;
            let Some(project_id) = project else {
                return Ok(());
            };
            let at = At {
                project_id,
                thread_id: thread,
                session_id: None,
                delivery_id: None,
            };
            add_item(writing, &at, &content).map(drop)
        });
        let kept: Result<(), ActError> = kept.await;
        if let Err(error) = kept {
            tracing::warn!(%error, "Could not say a start failed");
        }
    }

    /// Stops the session on a thread, or the one starting there: a start under way is called off, however far it got, and stops
    /// what it started itself, so this doesn't wait for it.
    pub async fn stop(&self, thread_id: &str) -> Result<(), ActError> {
        let core = &self.0;
        core.calls.stop(thread_id);
        // A stop also cancels a launch's recovery that hasn't taken the thread's lock yet.
        core.recovery.forget(thread_id);
        if core.calls.holds(thread_id) {
            return Ok(());
        }
        let (stopping, thread) = (core.clone(), thread_id.to_owned());
        let stop = async move {
            let stop = async {
                let Some(running) = stopping.on(&thread) else {
                    return false;
                };
                stopping
                    .stop_running(&running, StopRequest::Completed(StopReason::Stopped))
                    .await;
                true
            };
            stopping.locks.with_lock(&thread, stop).await
        };
        let stop = core.background.fork("Sessions.stop", &core.closing, stop);
        match stop.join().await.done() {
            Some(false) => Err(ErrorCode::NoSession.into()),
            _ => Ok(()),
        }
    }

    /// Stops every session as quitting does, the way `stop` does: each start is called off, each turn ends, each process
    /// stops, and all of it is recorded, for the next launch to carry on. Nothing starts from here on.
    pub async fn stop_all(&self) {
        let core = &self.0;
        core.reserve.leaving();
        let quit = async {
            // Whatever holds a thread's lock lets go of it once it is called off, and what it started is stopped with the rest.
            for thread in core.calls.close() {
                core.locks.with_lock(&thread, async {}).await;
            }
            let shutdown = || StopRequest::Completed(StopReason::Shutdown);
            let all = self.all();
            join_all(
                all.iter()
                    .map(|running| core.stop_running(running, shutdown())),
            )
            .await;
        };
        // The computer's time, whatever clock the sessions go by: quitting never waits on an agent for ever.
        if tokio::time::timeout(QUIT_WITHIN, quit).await.is_err() {
            tracing::warn!("Quit before every session had ended");
        }
        core.closing.close().await;
        core.connector.close().await;
    }
}
