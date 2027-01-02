//! An aside made a task while its lead waited only for that (`Shelves.carryOn` and `catchUp`,
//! packages/runtime/src/workflow/tasks/shelves.ts; `carryOnAsTask`, packages/runtime/src/workflow/runs/runs.ts): its call is
//! answered by what made it one, and its lead told to carry on, once. What it waits for is in [`crate::course::shelves`].

use althar_domain::kinds;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Envelope, fields};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::ActError;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_store::follow_ups::{AsideMade, End};
use althar_rt_store::reads::first;

use super::answering::{Answering, StuckSaid};
use super::carrying::StepAnswer;
use super::service::Runs;
use crate::course::shelves::{WaitsToBeTask, asides_made};

/// What its lead is told then, whoever made it a task.
const MADE: &str = "This is a task now, which is all you waited for. Carry on with what needed it: your worktree is set up, and you may install, build and run. If you have done it already, finish your step.";

impl Runs {
    /// The lead of an aside made a task told to carry on, by the press's own command: told once, however often this is given.
    pub(super) async fn goes_on_as_task(
        &self,
        made: &AsideMade,
        after_restart: bool,
    ) -> Result<(), SessionError> {
        let (sessions, instance) = (&self.0.sessions, &self.0.instance);
        let thread_id = made.thread_id.as_str();
        let envelope = Envelope {
            command_id: made.command_id.clone(),
            command_type: "thread.send",
            actor_id: instance.person_id.clone(),
            on_behalf_of: None,
            device_id: instance.device_id.clone(),
            aggregate_id: None,
            payload: fields! { "threadId" => thread_id, "made" => Json::Bool(true) },
        };
        let told = Message {
            quiet: true,
            ..Message::of(envelope.clone(), thread_id, MADE)
        };
        let Some(attention_id) = made.attention_id.clone() else {
            if sessions.on(thread_id).is_none() {
                return self.0.answered(told).await;
            }
            sessions.send(told).await?;
            return Ok(());
        };
        let answering = Answering {
            from: DecidedFrom::of(None, &envelope),
            envelope,
            attention_id: attention_id.clone(),
            said: StuckSaid::Goes(StepAnswer::Tell {
                note: MADE.to_owned(),
                quiet: true,
            }),
            sender: None,
            again: after_restart,
        };
        match self.answer_stuck(answering).await {
            Err(SessionError::Act(ActError::Refused(code)))
                if *code == ErrorCode::AttentionClosed =>
            {
                // Answered by the person's own words, it goes on with those. Answered by this, its step went on as Althar
                // stopped, maybe before it was told: told now, by the same command, so once.
                let command = made.command_id.clone();
                let own = self.0.read(move |connection| {
                    let own = "SELECT 1 FROM record_events WHERE aggregate_type = 'attention_request' AND aggregate_id = ?1
                        AND type = 'attention_request.answered' AND command_id = ?2";
                    first(connection, own, [&attention_id, &command], |_| Ok(()))
                });
                if after_restart && own.await?.is_some() {
                    sessions.send(told).await?;
                }
                Ok(())
            }
            answered => answered,
        }
    }

    /// Whether a thread's task left Scratch with its lead's call asking only for that: the call is answered then, and its
    /// lead carries on.
    pub(super) async fn made_task_since(&self, thread_id: &str) -> Result<bool, ActError> {
        let thread = thread_id.to_owned();
        let call = self.0.read(move |connection| {
            let task = "SELECT task_id FROM threads WHERE id = ?1 AND kind = 'task'";
            let task: Option<String> = first(connection, task, [&thread], |row| row.get(0))?;
            let Some(task) = task else {
                return Ok(None);
            };
            Ok(asides_made(connection, Some(&task))?.into_iter().next())
        });
        let Some(call) = call.await? else {
            return Ok(false);
        };
        self.owes_made(call).await?;
        Ok(true)
    }

    /// Owed, so a restart doesn't lose it: the lead of an aside that is a task already, whose call asked only that, goes on.
    async fn owes_made(&self, call: WaitsToBeTask) -> Result<(), ActError> {
        let follow_ups = self.0.follow_ups.clone();
        let owed = self.0.write(move |writing| {
            let made = End::AsideMade(AsideMade {
                thread_id: call.thread,
                command_id: writing.id::<kinds::Command>()?,
                attention_id: call.id,
            });
            Ok(follow_ups.owe(writing, &call.project, made)?)
        });
        self.0.follow_ups.release(owed.await?);
        Ok(())
    }

    /// At launch: leads whose call asked only to be made a task, and whose task is one already, carry on.
    pub fn catches_up_asides(&self) {
        let runs = self.clone();
        let catching = async move {
            let made = runs.0.read(|connection| asides_made(connection, None));
            let caught = async {
                for call in made.await? {
                    runs.owes_made(call).await?;
                }
                Ok::<_, ActError>(())
            };
            if let Err(error) = caught.await {
                tracing::warn!(%error, "Could not look for leads whose aside is a task already");
            }
        };
        let inner = &self.0;
        inner
            .background
            .fork("Shelves.catchUp", &inner.scope, catching);
    }
}
