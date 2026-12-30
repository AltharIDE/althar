//! Forgetting a coordinator's conversation (`forget`, packages/runtime/src/sessions/sessions.ts): its session ends, then what
//! was said goes, and what waits with it, so nothing of it reaches the session that starts next.

use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::{Cause, Envelope};
use althar_rt_store::{ActError, chat_view};

use super::Core;
use super::running::{StopReason, StopRequest};
use super::service::Sessions;

impl Sessions {
    /// Forgets the conversation of a project's coordinator. By work of its own, so a caller that gives up never leaves its
    /// session stopped and what was said still there.
    pub async fn forget(&self, envelope: Envelope, thread_id: &str) -> Result<(), ActError> {
        let (core, thread) = (self.0.clone(), thread_id.to_owned());
        let forgetting = Cause::carried(async move {
            let forget = core.forget(envelope, &thread);
            core.locks.with_lock(&thread, forget).await
        });
        let forgetting = (self.0.background).fork("Sessions.forget", &self.0.closing, forgetting);
        let closed = || Err(ErrorCode::NoSession.into());
        forgetting.join().await.done().unwrap_or_else(closed)
    }
}

impl Core {
    /// Under the thread's lock.
    async fn forget(self: &Arc<Self>, envelope: Envelope, thread_id: &str) -> Result<(), ActError> {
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
            self.stop_running(running, StopRequest::Completed(StopReason::Stopped))
                .await;
        }
        let (thread, ended) = (thread_id.to_owned(), running.is_some());
        let forget = self.ledger.write(None, move |writing| {
            chat_view::forget(writing, &envelope, &thread, ended)
        });
        forget.await
    }
}
