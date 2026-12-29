//! A turn Althar itself broke down in: whatever part of it panicked, the turn ends as one that failed, what its agent never
//! had goes back to wait, the thread says so, and the session goes on with its next.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::panic_said;
use althar_rt_store::items::recorder::Recorder;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane};
use futures_util::FutureExt as _;

use super::super::Core;
use super::super::running::{Given, Running, Spent};
use super::ending::{Ending, Unended};
use super::outcome::{Outcome, Stopped, Went};
use super::telling::Ready;

/// How long an agent has to take the stop of a turn Althar no longer hears.
const STOPS_WITHIN: Duration = Duration::from_secs(5);

/// A turn as it stood once it had gone, or broke down on its way: what ending it needs where that breaks down too.
#[derive(Clone)]
pub(super) struct Broken {
    ready: Arc<Ready>,
    turn_id: String,
    given: Vec<Given>,
    /// Its prompt went out, or may have.
    out: bool,
    /// It was heard to its end.
    heard: bool,
    stopped: Stopped,
    recording: Option<Recorder>,
}

impl Broken {
    pub fn of(running: &Running, ready: Arc<Ready>, turn_id: String, heard: bool) -> Self {
        let now = running.now();
        let turn = now.turn.as_ref();
        Self {
            ready,
            turn_id,
            given: turn.map(|turn| turn.inputs.clone()).unwrap_or_default(),
            // Not known, it may have: what it gave is never given again by itself.
            out: turn.is_none_or(|turn| turn.out),
            heard,
            stopped: turn.map_or((None, None), |turn| (turn.stopped_by, turn.stopped_after)),
            recording: turn.and_then(|turn| turn.recording.clone()),
        }
    }
}

impl Core {
    /// Ends a turn Althar broke down in: whether what waits is to be looked at again at once. What the agent never had waits
    /// for the next word, as giving it again may break down the same way.
    pub(super) async fn breaks(
        self: &Arc<Self>,
        running: &Arc<Running>,
        broken: Broken,
        panicked: &str,
    ) -> Result<bool, ActError> {
        tracing::error!(
            turn = broken.turn_id,
            thread = running.thread_id(),
            session = running.session_id,
            panicked,
            "A turn broke down in Althar"
        );
        // Its agent may still be at it, with nobody to hear it.
        if broken.out && !broken.heard {
            tokio::select! {
                stopped = running.session.interrupt() => if let Err(error) = stopped {
                    tracing::debug!(%error, "An agent couldn't be asked to end its turn");
                },
                () = self.background.clock().sleep(STOPS_WITHIN) => {}
            }
        }
        if let Some(recording) = &broken.recording {
            match AssertUnwindSafe(recording.end()).catch_unwind().await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::warn!(%error, "Could not record the end of a message");
                }
                Err(panicked) => {
                    let panicked = panic_said(&*panicked);
                    tracing::error!(panicked, "Recording the end of a message panicked");
                }
            }
        }
        {
            let mut now = running.now();
            now.turn = None;
            now.last.turn_ended_at = Some(self.now());
            if !broken.out {
                let given = broken.given.iter().map(|input| input.id.clone());
                now.broke_on = Some(given.collect());
            }
        }
        let (ready, out) = (&broken.ready, broken.out);
        if ready.copies.is_some() {
            self.copies.after_turn(running.project_id());
        }
        // Broken down once its end was recorded, that stands, and what follows from it was given as it went.
        if !self.is_open(&broken.turn_id).await? {
            return Ok(out && running.now().held.is_none());
        }
        let went = Went {
            broke: true,
            prevented: !out,
            received: out,
            ..Went::default()
        };
        let outcome = Outcome::of(went, ready.chosen.compacting, broken.stopped);
        let ending = Arc::new(Ending {
            end: outcome.end(running, &broken.turn_id),
            timings: None,
            goal: ready.chosen.works_on(),
            turn_id: broken.turn_id,
            outcome,
            given: broken.given,
        });
        let unended = Unended {
            ready: ready.clone(),
            spent: Spent::default(),
            ending,
        };
        self.records_end(running, unended).await?;
        Ok(out && running.now().held.is_none())
    }

    pub(super) async fn is_open(&self, turn_id: &str) -> Result<bool, ActError> {
        let turn = turn_id.to_owned();
        let open = self.reads.run(Lane::Interactive, move |connection| {
            let open =
                "SELECT 1 FROM turn_deliveries WHERE id = ?1 AND state IN ('pending', 'delivered')";
            first(connection, open, [turn], |row| row.get::<_, i64>(0))
        });
        Ok(open.await?.is_some())
    }
}
