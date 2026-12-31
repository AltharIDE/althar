//! Sessions at rest (`Sessions.idle`, `retire` and `wakeRetired`, packages/runtime/src/sessions/sessions.ts): one whose
//! context is full is woken to compact it, and a project's coordinator with nothing to do is let go of, whose next word
//! starts it again.

use std::sync::{Arc, Weak};
use std::time::Duration;

use althar_kit::background::First;
use althar_record::rusqlite::Connection;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, content};
use futures_util::future::join_all;

use super::errors::SessionError;
use super::ports::Times;
use super::running::{Now, Running, StopReason, StopRequest};
use super::sending::{input_waiting, project_of};
use super::{Core, locked};
use crate::input::waiting::stopped;
use crate::state::context::idle_long_enough;
use crate::state::thread::ThreadContext;

/// How often sessions at rest are looked at, at most.
const LOOK_EVERY: Duration = Duration::from_secs(60);

impl Now {
    /// Whether nothing is under way in it, nor about to be: a turn, a lead changed, a call, what it left running, or a turn's
    /// end still to record. A lead picked for its next turn is kept only here, so it waits for that turn.
    fn rests(&self) -> bool {
        self.turn.is_none()
            && self.unended.is_none()
            && !self.lead_held
            && !self.setting_lead
            && self.moves.next_lead.is_none()
            && !self.handing_over
            && self.held.is_none()
            && self.calls_open.is_empty()
            && self.background.iter().all(|left| left.ended.is_some())
    }
}

impl Core {
    /// Looks at the sessions at rest every so often, for as long as they run.
    pub(super) fn looks_at_rest(self: &Arc<Self>) {
        let Times {
            coordinator_idle,
            compaction_idle,
            ..
        } = self.times;
        let every = coordinator_idle.min(compaction_idle).min(LOOK_EVERY);
        let every = every.max(Duration::from_millis(1));
        let core = Arc::downgrade(self);
        let look = move || {
            let core = Weak::upgrade(&core);
            async move {
                if let Some(core) = core {
                    core.look_at_rest().await;
                }
            }
        };
        self.background
            .every("Sessions.idle", &self.closing, every, First::Interval, look);
    }

    async fn look_at_rest(self: &Arc<Self>) {
        let all: Vec<Arc<Running>> = self.running().values().cloned().collect();
        let looks = all.iter().map(|running| async move {
            if let Err(error) = self.looks_at(running).await {
                tracing::warn!(%error, "Could not check an idle session");
            }
        });
        join_all(looks).await;
    }

    async fn looks_at(self: &Arc<Self>, running: &Arc<Running>) -> Result<(), ActError> {
        {
            let now = running.now();
            if now.turn.is_some() || now.lead_held {
                return Ok(());
            }
        }
        let is_coordinator = matches!(running.thread, ThreadContext::Coordinator(_));
        if self.is_to_compact(running) {
            // A coordinator with a full context stays through the time its cache lasts, to compact before it is let go of.
            if !self.idle_due(running) {
                return Ok(());
            }
            if !is_coordinator || self.agents.out_until(&running.account).await?.is_none() {
                running.wake.offer(());
                return Ok(());
            }
        }
        if is_coordinator {
            let retiring = self.retires(running, |running| self.has_rested(running));
            let retired = self.locks.with_lock(running.thread_id(), retiring).await;
            return retired.map(drop);
        }
        Ok(())
    }

    /// Whether it has rested for long enough to be let go of, with nothing said to it.
    fn has_rested(&self, running: &Running) -> bool {
        let rests = {
            let now = running.now();
            now.rests() && idle_long_enough(now.last, self.now(), self.times.coordinator_idle)
        };
        rests
            && !running.is_busy(self.now(), &self.times)
            && !self.batches.pending(running.thread_id())
    }

    async fn has_waiting(&self, thread_id: &str) -> Result<bool, ActError> {
        let thread = thread_id.to_owned();
        let waits = move |connection: &Connection| input_waiting(connection, &thread);
        Ok(self.reads.run(Lane::Interactive, waits).await?)
    }

    /// Whether an agent is to start on what waits: not on what is held for the person, nor on what they stopped.
    async fn has_to_read(&self, thread_id: &str) -> Result<bool, ActError> {
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let waits = format!(
                "SELECT 1 FROM user_inputs i WHERE i.thread_id = ?1 AND i.state = 'queued' AND i.held_for_person = 0 AND NOT {} LIMIT 1",
                stopped("0")
            );
            first(connection, &waits, [thread], |row| row.get::<_, i64>(0))
        });
        Ok(read.await?.is_some())
    }

    /// Lets an idle session go for what waits for its worker: only while nothing is under way in it, nothing is left running and
    /// nothing waits to be said to it, all looked at with its thread's lock held. What is said to it after starts it again. Whether
    /// it went.
    pub(super) async fn retires_idle(
        self: &Arc<Self>,
        thread_id: &str,
        session_id: &str,
    ) -> Result<bool, ActError> {
        let retiring = async {
            let Some(running) = self.on(thread_id) else {
                return Ok(false);
            };
            if running.session_id != session_id {
                return Ok(false);
            }
            let is_quiet = |running: &Running| {
                let rests = running.now().rests();
                rests
                    && !running.is_busy(self.now(), &self.times)
                    && !self.batches.pending(thread_id)
            };
            self.retires(&running, is_quiet).await
        };
        self.locks.with_lock(thread_id, retiring).await
    }

    /// Lets go of a session that rests, as `has_rested` says, with its thread's lock held, which no start or handover takes
    /// meanwhile. It is marked before the last look at what waits: what is said from there starts it again as soon as its burst is
    /// over. Whether it went.
    async fn retires(
        self: &Arc<Self>,
        running: &Arc<Running>,
        has_rested: impl Fn(&Running) -> bool,
    ) -> Result<bool, ActError> {
        let thread_id = running.thread_id();
        let is_on = (self.on(thread_id)).is_some_and(|on| Arc::ptr_eq(&on, running));
        if !is_on
            || running.now().stopping
            || !has_rested(running)
            || self.has_waiting(thread_id).await?
        {
            return Ok(false);
        }
        if std::mem::replace(&mut running.now().stopping, true) {
            return Ok(false);
        }
        locked(&self.retired).insert(thread_id.to_owned());
        let waiting = self.has_waiting(thread_id).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not check an idle coordinator's queue");
            true
        });
        if waiting || !has_rested(running) {
            {
                let mut now = running.now();
                // Unless someone else stops it meanwhile.
                now.stopping = now.stop_intent.is_some();
                let stopping = now.stopping;
                if let Some(said) = &mut now.said {
                    said.stopping = stopping;
                }
            }
            locked(&self.retired).remove(thread_id);
            running.wake.offer(());
            return Ok(false);
        }
        self.stop_running(running, StopRequest::Completed(StopReason::Idle))
            .await;
        Ok(true)
    }

    /// Whether a thread's coordinator was let go of as it rested, and hasn't started since.
    pub(super) fn is_retired(&self, thread_id: &str) -> bool {
        locked(&self.retired).contains(thread_id)
    }

    /// Starts a coordinator let go of again on what was said to it, once its thread is free. A stop from here calls it off.
    pub(super) fn wakes_again(self: &Arc<Self>, thread_id: &str) {
        let (core, thread) = (self.clone(), thread_id.to_owned());
        let (call, since) = self.calls.asked(thread_id);
        let waking = async move {
            let _call = call;
            let woken = async {
                if core.has_to_read(&thread).await? {
                    core.start_last(&thread, None, None, false, since).await?;
                }
                Ok::<_, SessionError>(())
            };
            let Err(error) = woken.await else { return };
            // One started meanwhile has what was said; and a stop, or Althar closing, is no failure.
            if error.is_stopped() || error.is_quit() || core.on(&thread).is_some() {
                return;
            }
            tracing::warn!(%error, thread, "Could not wake an idle coordinator");
            if let Err(error) = core.say_asleep(&thread, &error).await {
                tracing::warn!(%error, "Could not record the coordinator's wake failure");
            }
        };
        self.background
            .fork("Sessions.wakeAgain", &self.closing, waking);
    }

    /// Says in its thread that a coordinator didn't start again on what waits there.
    async fn say_asleep(&self, thread_id: &str, why: &SessionError) -> Result<(), ActError> {
        if !self.has_to_read(thread_id).await? {
            return Ok(());
        }
        let next = match why {
            SessionError::Failed(failed) => failed.summary.as_str(),
            SessionError::Act(_) => "Send another message to try again.",
        };
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "error",
            "title" => "The coordinator couldn’t start.",
            "description" => format!("{next} Your earlier message is still queued."),
        };
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            project_of(connection, &thread)
        });
        let Some(project_id) = read.await? else {
            return Ok(());
        };
        let at = At {
            project_id,
            thread_id: thread_id.to_owned(),
            session_id: None,
            delivery_id: None,
        };
        let said = self.ledger.write(None, move |writing| {
            add_item(writing, &at, &content).map(drop)
        });
        said.await
    }
}
