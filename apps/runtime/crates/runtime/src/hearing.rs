//! The threads the person's errands are kept in, told as a step of one can be taken (`wake`, packages/runtime/src/
//! coordinator/mergeLine.ts), over this runtime's sessions: news, quietly, as a turn of its own, never the person's word.

use althar_domain::kinds;
use althar_kit::errors::ErrorCode;
use althar_record::{Envelope, Ledger, Writing, fields};
use althar_rt_coordinator::saying::{Coordinator, is_unavailable};
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, Reads};
use althar_rt_workflow::line::Hears;
use futures_util::future::BoxFuture;

/// The coordinators' threads, and those of tasks whose leads kept an errand on the person's word there.
pub struct Threads {
    pub coordinator: Coordinator,
    pub sessions: Sessions,
    pub instance: Instance,
    pub ledger: Ledger,
    pub reads: Reads,
}

impl Threads {
    async fn told(&self, thread_id: &str, body: &str) -> Result<(), ActError> {
        let thread = thread_id.to_owned();
        let kind = self.reads.run(Lane::Background, move |connection| {
            let kind = "SELECT kind FROM threads WHERE id = ?1";
            first(connection, kind, [thread], |row| row.get::<_, String>(0))
        });
        let Some(kind) = kind.await? else {
            return Ok(());
        };
        let coordinators = kind == "coordinator";
        let making = |writing: &Writing<'_>| Ok::<_, ActError>(writing.id::<kinds::Command>()?);
        let envelope = Envelope {
            command_id: self.ledger.write(None, making).await?,
            command_type: match coordinators {
                true => "coordinator.news",
                false => "thread.send",
            },
            actor_id: self.instance.system_id.clone(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload: match coordinators {
                true => fields! {},
                false => fields! { "threadId" => thread_id },
            },
        };
        let news = Message {
            news: true,
            quiet: true,
            ..Message::of(envelope, thread_id, body)
        };
        let said = match coordinators {
            true => self.coordinator.say(news).await,
            // Started again where it has no session, its task merged and done or not, as after a restart.
            false => self.lead_hears(thread_id, news).await,
        };
        match said {
            Ok(()) => Ok(()),
            // What was said waits for the one that starts.
            Err(SessionError::Act(ActError::Refused(code)))
                if *code == ErrorCode::SessionRunning =>
            {
                Ok(())
            }
            Err(error) if is_unavailable(&error) => {
                tracing::warn!(%error, "An errand’s thread has no agent that can start: its news waits for one");
                Ok(())
            }
            Err(SessionError::Act(error)) => Err(error),
            // Its thread says why it didn't start.
            Err(SessionError::Failed(failed)) => {
                tracing::warn!(why = %failed.summary, "Could not wake a thread for its errand");
                Ok(())
            }
        }
    }

    async fn lead_hears(&self, thread_id: &str, news: Message) -> Result<(), SessionError> {
        self.sessions.may_run(thread_id).await?;
        self.sessions.send(news).await?;
        if self.sessions.on(thread_id).is_none() {
            self.sessions.start_last(thread_id).await?;
        }
        Ok(())
    }
}

impl Hears for Threads {
    fn hears(&self) -> bool {
        true
    }

    fn wake(&self, thread_id: String, body: String) -> BoxFuture<'_, Result<(), ActError>> {
        Box::pin(async move { self.told(&thread_id, &body).await })
    }
}
