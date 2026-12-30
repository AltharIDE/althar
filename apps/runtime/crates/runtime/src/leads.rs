//! The tasks' leads, as their pull requests' listening tells them what was heard (`Lead`), over this runtime's sessions.

use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_record::{Envelope, fields};
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::Instance;
use althar_rt_workflow::changes::lead::{Idle, Lead, Told};
use althar_rt_workflow::failed::Failed;
use futures_util::future::BoxFuture;

use crate::running::LEADS_RUN;

/// How often a thread's agent is looked at while something waits for it to be done.
const IDLE_EVERY: Duration = Duration::from_millis(250);

/// The agents that lead tasks.
pub struct Leads {
    pub sessions: Sessions,
    pub instance: Instance,
    pub clock: SharedClock,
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
            let envelope = Envelope {
                command_id: told.command_id,
                command_type: "thread.send",
                actor_id: self.instance.system_id.clone(),
                on_behalf_of: None,
                device_id: self.instance.device_id.clone(),
                aggregate_id: None,
                payload: fields! { "threadId" => thread_id, "heard" => told.link_id.as_str() },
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
            let began = self.clock.now_millis();
            let within = i64::try_from(within.as_millis()).unwrap_or(i64::MAX);
            loop {
                match self.sessions.is_busy(&thread_id) {
                    None => return Idle::Gone,
                    Some(false) => return Idle::Idle,
                    Some(true) if self.clock.now_millis() - began >= within => return Idle::Late,
                    Some(true) => self.clock.sleep(IDLE_EVERY).await,
                }
            }
        })
    }

    fn host_moved(&self, project_id: &str) {
        self.sessions.host_moved(project_id);
    }
}
