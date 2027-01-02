//! A session stopped (`stopRunning`, packages/runtime/src/sessions/sessionConnections.ts): the turn running ends first, then
//! the session. An agent that doesn't end its turn when asked is stopped with its process, so stopping never waits on it
//! for ever; the turn it was on is recorded as cut short.

use std::sync::Arc;

use althar_rt_store::ActError;

use super::Core;
use super::keeping::stop_requested;
use super::running::{Running, StopRequest};
use crate::input::waiting::keep_stopped;

impl Core {
    /// Keeps a stop on what waits in the thread, however far it gets, so no launch carries it on: with no session there to have
    /// been stopped, as one starts, and stopped again after more was said, its session's own stop says too little.
    pub(super) async fn keep_stopped(&self, thread_id: &str) {
        let (thread, system) = (thread_id.to_owned(), self.instance.system_id.clone());
        let kept = self
            .ledger
            .write(None, move |writing| keep_stopped(writing, &thread, &system));
        if let Err(error) = kept.await {
            tracing::error!(%error, "Could not keep that a thread was stopped");
        }
    }

    /// Stops it, and waits until it has ended. The first intent counts, and is recorded before anything of it is stopped.
    pub(super) async fn stop_running(
        self: &Arc<Self>,
        running: &Arc<Running>,
        request: StopRequest,
    ) {
        // Behind whoever asks, so one that gives up waiting never leaves it half stopped.
        let (core, of) = (self.clone(), running.clone());
        let stopping = async move { core.stops(&of, request).await };
        let stopping = self
            .background
            .fork("Sessions.stopRunning", &self.closing, stopping);
        stopping.join().await;
        running.ended.wait().await;
    }

    async fn stops(self: &Arc<Self>, running: &Arc<Running>, request: StopRequest) {
        let first = {
            let mut now = running.now();
            now.stopping = true;
            let first = now.stop_intent.is_none();
            now.stop_intent.get_or_insert_with(|| request.clone());
            first
        };
        if first {
            let (keeper, of) = (self.keeper.clone(), running.clone());
            let kept = self.ledger.write(None, move |writing| {
                stop_requested(writing, &keeper, &of, &request)
            });
            let kept: Result<(), ActError> = kept.await;
            if let Err(error) = kept {
                tracing::error!(%error, "Could not persist session stop intent");
            }
            running.stop_recorded.open();
        }
        running.stop_recorded.wait().await;
        let intent = running
            .now()
            .stop_intent
            .clone()
            .unwrap_or(StopRequest::Lost);
        // What it asked the person stays for them, though its turn ends now: the answer goes to the agent on the thread
        // next.
        self.questions.release(&running.session_id).await;
        let asked = async {
            let sent = running
                .now()
                .turn
                .as_ref()
                .map(|turn| turn.prompt_sent.clone());
            if let Some(sent) = sent {
                sent.wait().await;
                if let Err(error) = running.session.interrupt().await {
                    tracing::debug!(%error, "An agent couldn't be asked to end its turn");
                }
            }
            // The turn is recorded before the session is, unless that waits for room on the disk.
            let _delivering = tokio::select! {
                delivering = running.delivering.lock() => Some(delivering),
                () = running.out_of_room() => None,
            };
            running.ask_to_stop(intent.clone());
        };
        let ended = tokio::select! {
            () = asked => true,
            () = self.background.clock().sleep(self.times.stop_grace) => false,
        };
        if !ended {
            running.ask_to_stop(intent);
        }
        running.ended.wait().await;
    }
}
