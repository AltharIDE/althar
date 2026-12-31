//! A review's lead, told to read the pull request (`leadOn`, `lead`, packages/runtime/src/workflow/reviews/reviews.ts): at
//! once, or, planned, as its plan starts.

use althar_domain::kinds;
use althar_record::json::Json;
use althar_record::{Envelope, fields};
use althar_rt_place::reviewing::{pull_request_words, review_of};
use althar_rt_sessions::sessions::Asked as Start;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::starting::{Lead, Leading};
use super::{Inner, Reviews};
use crate::plans::no_agent;

impl Inner {
    /// Any agent Althar has leads a review, whatever its sandbox holds it to: what it publishes stays a draft the person
    /// posts, and its commands run in its sandbox.
    pub(super) fn can_lead(&self, agent_id: &str) -> Result<(), ActError> {
        match self.agents.find(agent_id) {
            Some(_) => Ok(()),
            None => Err(no_agent()),
        }
    }

    /// Tells its lead to start, and starts it. One that couldn't says why in the task's thread, where the person starts
    /// another.
    pub(super) async fn leads(
        &self,
        (thread_id, url, name): (&str, &str, &str),
        lead: &Lead,
        actor_id: &str,
    ) -> Result<Leading, ActError> {
        let id = self.ledger.write(None, |writing| {
            Ok::<_, ActError>(writing.id::<kinds::Command>()?)
        });
        let envelope = Envelope {
            command_id: id.await?,
            command_type: "thread.send",
            actor_id: actor_id.to_owned(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload: fields! { "threadId" => thread_id, "review" => url },
        };
        let body = format!("Review {name}, then draft your review with draft_review.");
        let message = Message {
            quiet: true,
            ..Message::of(envelope, thread_id, &body)
        };
        self.sessions.send(message).await?;
        let start = Start {
            thread_id: thread_id.to_owned(),
            agent_id: lead.agent_id.clone(),
            model: lead.model.clone(),
            effort: lead.effort.clone(),
            account_id: None,
        };
        Ok(match Box::pin(self.sessions.start(start)).await {
            Ok(_) => Leading::Yes,
            Err(failed) if failed.error.is_stopped() => Leading::Stopped,
            Err(failed) => {
                tracing::warn!(error = %failed, "A review’s lead could not start");
                Leading::No
            }
        })
    }

    async fn lead(&self, task_id: &str, step: &Json, actor_id: &str) -> Result<(), ActError> {
        let lead = Lead::of(step);
        let task = task_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let thread = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
            let thread: Option<String> = first(connection, thread, [&task], |row| row.get(0))?;
            Ok::<_, ReadError>(thread.zip(review_of(connection, &task)?))
        });
        let Some((thread, review)) = read.await? else {
            return Err(ActError::not_found("task", task_id));
        };
        let reviewed = &review.reviewed;
        self.can_lead(&lead.agent_id)?;
        let of = (
            thread.as_str(),
            reviewed.url.as_str(),
            &*pull_request_words(reviewed),
        );
        self.leads(of, &lead, actor_id).await.map(drop)
    }
}

impl Reviews {
    /// Starts the lead of a planned review in its thread, on its plan's one step.
    pub(crate) async fn lead(
        &self,
        task_id: &str,
        step: &Json,
        actor_id: &str,
    ) -> Result<(), ActError> {
        self.0.lead(task_id, step, actor_id).await
    }
}
