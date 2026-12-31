//! The tasks' leads, as their pull requests' listening tells them what was heard (`Lead`), over this runtime's sessions.

use std::time::Duration;

use althar_agents::connection::Decided;
use althar_record::Envelope;
use althar_record::json::Json;
use althar_record::ledger::pressed;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::Instance;
use althar_rt_workflow::changes::lead::{Idle, Lead, Leave, Told};
use althar_rt_workflow::failed::Failed;
use futures_util::future::BoxFuture;

use crate::running::LEADS_RUN;

/// The agents that lead tasks.
pub struct Leads {
    pub sessions: Sessions,
    pub instance: Instance,
}

/// An agent that didn't start said why in its thread: here it is only that it didn't.
fn failed(error: SessionError) -> Failed {
    match error {
        SessionError::Failed(failed) => Failed::Unstarted(failed.summary),
        SessionError::Act(error) => Failed::Act(error),
    }
}

impl Lead for Leads {
    fn hears(&self) -> bool {
        LEADS_RUN
    }

    fn running(&self, thread_id: &str) -> bool {
        self.sessions.on(thread_id).is_some()
    }

    fn tell(&self, told: Told) -> BoxFuture<'_, Result<String, Failed>> {
        Box::pin(async move {
            let thread_id = told.thread_id.as_str();
            let (what, of) = told.about;
            let mut payload = vec![
                ("threadId".to_owned(), thread_id.into()),
                (what.to_owned(), of.into()),
            ];
            if let Some(attempt) = told.attempt {
                payload.push(("attempt".to_owned(), attempt.into()));
            }
            let envelope = Envelope {
                command_id: told.command_id,
                command_type: "thread.send",
                actor_id: (told.actor_id).unwrap_or_else(|| self.instance.system_id.clone()),
                on_behalf_of: None,
                device_id: pressed::device().unwrap_or_else(|| self.instance.device_id.clone()),
                aggregate_id: None,
                payload: Json::Fields(payload),
            };
            let message = Message {
                quiet: true,
                note: told.note,
                ..Message::of(envelope, thread_id, &told.body)
            };
            Ok(self.sessions.send(message).await?.input_id)
        })
    }

    fn start_last(&self, thread_id: String) -> BoxFuture<'_, Result<bool, Failed>> {
        Box::pin(async move {
            self.sessions.may_run(&thread_id).await?;
            (self.sessions.start_last(&thread_id).await).map_err(failed)
        })
    }

    fn until_idle(&self, thread_id: String, within: Duration) -> BoxFuture<'_, Idle> {
        Box::pin(async move {
            match self.sessions.until_idle(&thread_id, within).await {
                None => Idle::Gone,
                Some(true) => Idle::Idle,
                Some(false) => Idle::Late,
            }
        })
    }

    fn host_moved(&self, project_id: &str) {
        self.sessions.host_moved(project_id);
    }

    fn asks_leave(&self, thread_id: String, call: String, command: String) -> BoxFuture<'_, Leave> {
        Box::pin(async move {
            let asked = self.sessions.ask_permission(&thread_id, call, &command);
            match asked.await {
                None => Leave::Gone,
                Some(answer) if answer.decision == Decided::Allow => Leave::Given,
                Some(answer) => Leave::Refused(answer.reason),
            }
        })
    }
}
