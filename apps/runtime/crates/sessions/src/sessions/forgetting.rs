//! Forgetting a coordinator's conversation (`forget`, packages/runtime/src/sessions/sessions.ts): its session ends, then what
//! was said goes, and what waits with it, so nothing of it reaches the session that starts next. What the person says as that
//! session stops, which may take a while, is the next one's, and starts it (`Core::starts_on_what_was_said`).

use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::{Cause, Envelope, Lane};
use althar_rt_store::ActError;
use althar_rt_store::chat_view::{self, Forgetting};
use althar_rt_store::live::TurnStopper;

use super::Core;
use super::running::{StopReason, StopRequest};
use super::service::Sessions;

impl Sessions {
    /// Forgets the conversation of a project's coordinator. By work of its own, so a caller that gives up never leaves its
    /// session stopped and what was said still there.
    pub async fn forget(&self, envelope: Envelope, thread_id: &str) -> Result<(), ActError> {
        let (core, thread) = (self.0.clone(), thread_id.to_owned());
        let forgetting = Cause::carried(async move {
            let of = thread.clone();
            let asked = core.reads.run(Lane::Interactive, move |connection| {
                chat_view::forgetting_now(connection, &of)
            });
            let forget = core.forget(envelope, &thread, asked.await?);
            core.locks.with_lock(&thread, forget).await
        });
        let forgetting = (self.0.background).fork("Sessions.forget", &self.0.closing, forgetting);
        let closed = || Err(ErrorCode::NoSession.into());
        forgetting.join().await.done().unwrap_or_else(closed)
    }
}

impl Core {
    /// Under the thread's lock.
    async fn forget(
        self: &Arc<Self>,
        envelope: Envelope,
        thread_id: &str,
        asked: Forgetting,
    ) -> Result<(), ActError> {
        let (of, thread) = (envelope.clone(), thread_id.to_owned());
        let before = self.ledger.write(None, move |writing| {
            chat_view::has_forgotten(writing, &of, &thread)
        });
        // Asked for again, as where its answer was lost: the session that started since goes on.
        if before.await? {
            return Ok(());
        }
        let running = self.on(thread_id);
        if let Some(running) = &running {
            // What is said from here is said after it, though the session has yet to hear of it.
            running.now().leaving = true;
            self.stop_running(
                running,
                StopRequest::Completed(StopReason::Stopped(Some(TurnStopper::Person))),
            )
            .await;
        }
        let (thread, ended) = (
            thread_id.to_owned(),
            running.map(|running| running.session_id.clone()),
        );
        let forget = self.ledger.write(None, move |writing| {
            chat_view::forget(writing, &envelope, &thread, &asked, ended.as_deref())
        });
        forget.await
    }
}
