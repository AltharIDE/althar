//! A turn stopped, by the person or by Althar (`interrupt`, packages/runtime/src/sessions/sessions.ts): only once its agent
//! has its prompt, and only the turn that was asked to stop, never one that began while the stop was on its way. One whose
//! prompt hasn't gone out by then never goes, one still being made ready among them: what it was given waits.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::Latch;
use althar_kit::errors::ErrorCode;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::Core;
use super::running::Running;

/// How long a stop waits for its turn's prompt to go out: one that never does has nothing to cancel.
const PROMPT_WITHIN: Duration = Duration::from_secs(5);

/// The turn a stop is for, as it stood when it was asked.
pub(super) struct Stopping {
    turn_id: String,
    prompt_sent: Arc<Latch>,
}

/// A stop asked for while no turn had begun, with who asked and where the thread's line stood then, by its newest input's
/// place.
#[derive(Clone, Copy, Debug)]
pub(super) struct StopNext {
    pub by: Option<TurnStopper>,
    pub after: i64,
    /// A turn was being made ready then.
    pub readied: bool,
}

impl Running {
    /// The turn running now, for a stop of it, asked for as the thread's line stood `after`, where whoever asks holds what
    /// was said by then. One yet to begin is called off as it is claimed, unless it gives something said since.
    pub(super) fn turn_to_stop(
        &self,
        by: Option<TurnStopper>,
        after: Option<i64>,
    ) -> Option<Stopping> {
        let mut now = self.now();
        let readied = now.lead_held;
        let Some(turn) = now.turn.as_mut() else {
            now.stop_next = after.map(|after| StopNext { by, after, readied });
            return None;
        };
        // Who stops it: its end says so, and the person's stop in the thread. The first stop's cancellation is the one the
        // agent answers, so one asked while it still answers never takes its cause.
        turn.stopped_by = turn.stopped_by.or(by);
        turn.stop_asked = true;
        turn.stopped_after = after.or(turn.stopped_after);
        Some(Stopping {
            turn_id: turn.id.clone(),
            prompt_sent: turn.prompt_sent.clone(),
        })
    }
}

impl Running {
    /// The goal's own turn by its id, for a stop of it, where it is the one running.
    pub(super) fn goal_turn_to_stop(&self, turn_id: &str) -> Option<Stopping> {
        let mut now = self.now();
        let turn = now.turn.as_mut();
        let turn = turn.filter(|turn| turn.goal_round && turn.id == turn_id)?;
        turn.stop_asked = true;
        Some(Stopping {
            turn_id: turn.id.clone(),
            prompt_sent: turn.prompt_sent.clone(),
        })
    }
}

impl Core {
    /// Stops the turn running on a thread, if one is. In the background, whoever asks doesn't wait for its agent.
    pub(super) async fn interrupt(
        self: &Arc<Self>,
        thread_id: &str,
        by: Option<TurnStopper>,
        background: bool,
    ) -> Result<(), ActError> {
        let running = self.on(thread_id);
        // Who stops a turn running, before anything is waited for: a stop asked meanwhile isn't the first.
        if let Some(running) = &running
            && let Some(turn) = running.now().turn.as_mut()
        {
            turn.stopped_by = turn.stopped_by.or(by);
        }
        let after = Some(self.said_until(thread_id).await);
        // The person's stop of a turn is one of the goal it works toward too, whose next turn would go on with it.
        if by == Some(TurnStopper::Person) {
            self.pauses_goal(thread_id).await;
        }
        let running = running.ok_or(ErrorCode::NoSession)?;
        let Some(stopping) = running.turn_to_stop(by, after) else {
            return Ok(());
        };
        if background {
            self.cancel_beside(&running, stopping);
        } else {
            self.cancel(&running, stopping).await;
        }
        Ok(())
    }

    /// Where a thread's line stands, by its newest input's place. Not known, all that comes counts as said before: what a
    /// stop holds for the person's word waits rather than goes.
    async fn said_until(&self, thread_id: &str) -> i64 {
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let newest = "SELECT coalesce(max(sequence), 0) FROM user_inputs WHERE thread_id = ?1";
            first(connection, newest, [thread], |row| row.get(0))
        });
        let newest: Result<Option<i64>, ReadError> = read.await;
        newest.map_or(i64::MAX, Option::unwrap_or_default)
    }

    /// Stops it off the path that delivers, as its agent may never say it did: nothing of the runtime's is under way while it
    /// takes its time.
    pub(super) fn cancel_beside(self: &Arc<Self>, running: &Arc<Running>, stopping: Stopping) {
        let (core, of) = (self.clone(), running.clone());
        self.background
            .run("Sessions.interrupt", &running.scope, |_| async move {
                core.cancel(&of, stopping).await;
            });
    }

    async fn cancel(&self, running: &Arc<Running>, stopping: Stopping) {
        // Asked to stop before the prompt has reached the agent, there is nothing to cancel yet: the agent would take the stop
        // for the turn before this one, or lose it, while its prompt goes on.
        let clock = self.background.clock();
        let sent = tokio::select! {
            biased;
            () = stopping.prompt_sent.wait() => true,
            () = clock.sleep(PROMPT_WITHIN) => false,
        };
        let runs = {
            let now = running.now();
            (now.turn.as_ref()).is_some_and(|turn| turn.id == stopping.turn_id)
        };
        let is_on = (self.on(running.thread_id())).is_some_and(|on| Arc::ptr_eq(&on, running));
        if sent
            && runs
            && is_on
            && let Err(error) = running.session.interrupt().await
        {
            tracing::debug!(%error, "An agent couldn't be asked to end its turn");
        }
    }
}
