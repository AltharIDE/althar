//! What the person answered a task's agent (`answer` and the answers kept for a place,
//! packages/runtime/src/workflow/runs/runs.ts; `answered` and `readAnswer`, recovery.ts there; `tellLead`,
//! packages/runtime/src/workflow/tasks/situations.ts). The agent that asked carries on with it once it has a place among the
//! agents at work on this computer; its session gone, the answer waits in the thread, for the one on it, or one started for it.

use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::rusqlite::Connection;
use althar_rt_place::policy::answers::{
    answer_envelope, answered_question, aside_envelope, aside_words, earlier_words, told_as,
};
use althar_rt_place::policy::questions::{Answered, QuestionAnswered};
use althar_rt_read::standing::line::queue::{Order, Waiter, Waits};
use althar_rt_sessions::input::waiting::waits_for_agent;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::follow_ups::CallClosed;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::service::{Inner, Runs};
use super::watching::Called;
use crate::busy::{Entering, Hold, Starts};

/// Whose thread a question was asked on: its task's, by its lead or its reviewer.
fn asked_by(
    connection: &Connection,
    attention_id: &str,
) -> Result<Option<(String, bool)>, ReadError> {
    let by = "SELECT q.task_id, t.kind IS 'step' FROM attention_requests q LEFT JOIN threads t ON t.id = q.thread_id
        WHERE q.id = ?1 AND q.task_id IS NOT NULL";
    first(connection, by, [attention_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })
}

/// The lead's step under way on a thread, or waiting on the person.
struct OwnStep {
    task: String,
    attempt: String,
    waits: bool,
}

fn own_step(connection: &Connection, thread_id: &str) -> Result<Option<OwnStep>, ReadError> {
    let step = "SELECT r.task_id, a.id, a.state = 'waiting_attention' FROM threads t
        JOIN runs r ON r.task_id = t.task_id AND r.state = 'running'
        JOIN workflow_executions e ON e.run_id = r.id
        JOIN nodes n ON n.execution_id = e.id AND n.node_key IN ('implement', 'settle')
        JOIN node_attempts a ON a.node_id = n.id AND a.state IN ('running', 'waiting_attention')
        WHERE t.id = ?1 AND t.kind = 'task'
        ORDER BY a.admitted_at DESC LIMIT 1";
    first(connection, step, [thread_id], |row| {
        Ok(OwnStep {
            task: row.get(0)?,
            attempt: row.get(1)?,
            waits: row.get(2)?,
        })
    })
}

/// Whether the person still has something of a run's to answer; none where no run goes on or is stopped.
fn run_asks(connection: &Connection, thread_id: &str) -> Result<Option<bool>, ReadError> {
    let asks = "SELECT EXISTS (SELECT 1 FROM attention_requests q WHERE q.task_id = r.task_id
          AND q.kind IN ('question', 'stuck') AND q.state = 'open')
        FROM threads t JOIN runs r ON r.task_id = t.task_id AND r.state IN ('running', 'suspended') WHERE t.id = ?1 LIMIT 1";
    first(connection, asks, [thread_id], |row| row.get(0))
}

impl Runs {
    /// The person's answer to a question of a task's agent, which carries on with it at once where it has a place among those
    /// at work here; without one the answer is kept, and told once one frees.
    pub async fn answer_question(&self, given: QuestionAnswered) -> Result<(), SessionError> {
        let inner = &self.0;
        let id = given.attention_id.clone();
        let of = id.clone();
        let by = inner
            .read(move |connection| asked_by(connection, &of))
            .await?;
        let admits = inner.own();
        let places = move |writing: &althar_record::Writing<'_>| match by {
            // No agent of a task's asked it, so none needs a place.
            None => Ok(Some(None)),
            Some((task, review)) => {
                let asked = Entering {
                    review,
                    order: Order::Person,
                    ..Entering::first(&task)
                };
                Ok(admits.enter(writing, &asked)?.map(Some))
            }
        };
        let questions = inner.sessions.questions();
        let (answered, place) = questions.answer_placed(given, places).await?;
        let Some(_place) = place else {
            inner.busy.wake();
            return Ok(());
        };
        inner.tells_answer(&id, answered).await
    }

    /// Starts the answers that wait for a place as each gets one, from here on.
    pub(super) fn starts_answers(&self) {
        let answers = Arc::new(Kept(self.called()));
        self.0.busy.starts(Waits::Answer, answers);
    }
}

/// The answers kept while there was no place for their agents to carry on.
struct Kept(Called);

impl Starts for Kept {
    fn start(&self, waiter: Waiter, place: Hold) -> BoxFuture<'static, Result<(), ActError>> {
        let runs = self.0.runs();
        Box::pin(async move {
            let _place = place;
            let Some(Runs(inner)) = runs else {
                return Ok(());
            };
            let answered = inner.sessions.questions().tell(&waiter.id).await?;
            match inner.tells_answer(&waiter.id, answered).await {
                Err(SessionError::Act(error)) => Err(error),
                Err(SessionError::Failed(failed)) => {
                    tracing::warn!(why = %failed.summary, "Could not start an agent for an answer kept for it");
                    Ok(())
                }
                Ok(()) => Ok(()),
            }
        })
    }
}

impl Inner {
    /// What a thread is told of an answer to a question whose agent has gone.
    pub(super) fn earlier_answer(
        &self,
        attention_id: &str,
        thread_id: &str,
        body: &str,
    ) -> Message {
        let (person, device) = (&self.instance.person_id, &self.instance.device_id);
        let envelope = answer_envelope(person, device, thread_id, attention_id);
        Message {
            quiet: true,
            answers: Some(attention_id.to_owned()),
            ..Message::of(envelope, thread_id, body)
        }
    }

    /// Tells an answer whose agent has gone to the one on its thread, or one started for it; nothing where it was told.
    async fn tells_answer(
        &self,
        attention_id: &str,
        answered: Answered,
    ) -> Result<(), SessionError> {
        let Answered::ToTell(mut told) = answered else {
            return Ok(());
        };
        let body = std::mem::take(&mut told.body);
        let message = self.earlier_answer(attention_id, &told.thread_id, &body);
        let telling: BoxFuture<'_, _> = Box::pin(self.answered(message));
        let questions = self.sessions.questions();
        (questions.tells(attention_id, *told, telling, |_| false)).await
    }

    /// Queues an answer on its thread, quietly, and has it read: by the agent on it, or one started for it. Queued first, so
    /// the agent that starts reads it in its first turn.
    pub(super) async fn answered(&self, message: Message) -> Result<(), SessionError> {
        let thread_id = message.thread_id.clone();
        self.sessions.send(message).await?;
        self.reads_answer(&thread_id, false).await
    }

    /// Starts the lead on a thread to read the answer that waits there: a run's lead step that waited on it carries on, its
    /// lead started as a stuck step's is when told what to do; otherwise the agent last on the thread starts again. Told so by
    /// a launch after the one the answer was given to (`owed`), it leaves a run that carries on by itself, or waits on the
    /// person still, to that.
    async fn reads_answer(&self, thread_id: &str, owed: bool) -> Result<(), SessionError> {
        if self.sessions.on(thread_id).is_some() {
            return Ok(());
        }
        let thread = thread_id.to_owned();
        let read = self.read(move |connection| {
            let step = own_step(connection, &thread)?;
            Ok((step, run_asks(connection, &thread)?))
        });
        let (step, asks) = read.await?;
        let waits = step.as_ref().is_some_and(|step| step.waits);
        if owed && asks.is_some_and(|asks| asks || !waits) {
            return Ok(());
        }
        if let Some(step) = step
            && let Some(run) = self.current(&step.task).await?
        {
            let session_id = self.lead_on(&run, None).await?;
            let on = (session_id.as_str(), run.thread.as_str());
            self.begins(&run, &step.attempt, on, true).await?;
            return Ok(());
        }
        match self.sessions.start_last(thread_id).await {
            // One started meanwhile reads it too.
            Err(SessionError::Act(ActError::Refused(code)))
                if *code == ErrorCode::SessionRunning =>
            {
                Ok(())
            }
            started => started.map(drop),
        }
    }

    /// The lead of a call it went on without, or whose agent had gone as it was answered, is told what the person answered:
    /// once, as told again it is the same message, by the call. After a restart it only waits on the thread, for what carries
    /// the lead on then to read, or, where nothing does, an agent started for it.
    pub(super) async fn answered_since(
        &self,
        call: &CallClosed,
        after_restart: bool,
    ) -> Result<(), SessionError> {
        let thread = call.thread_id.clone();
        let of = self.read(move |connection| {
            let of = "SELECT t.kind, k.state FROM threads t LEFT JOIN tasks k ON k.id = t.task_id WHERE t.id = ?1";
            first(connection, of, [&thread], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
        });
        let Some((kind, state)) = of.await?.filter(|(kind, _)| kind != "coordinator") else {
            return Ok(());
        };
        let (message, queued) = match &call.set_aside {
            Some(aside) => {
                let body = aside_words(aside);
                let by = (
                    self.instance.system_id.as_str(),
                    self.instance.device_id.as_str(),
                );
                let on = (call.thread_id.as_str(), call.attention_id.as_str());
                let said = Message {
                    quiet: true,
                    ..Message::of(aside_envelope(by, on, &body), &call.thread_id, &body)
                };
                (said, None)
            }
            // A question's answer, which the launch it was given to had no time to tell, or couldn't.
            None => {
                let id = call.attention_id.clone();
                let question = self.read(move |connection| answered_question(connection, &id));
                let Some(question) = question.await? else {
                    return Ok(());
                };
                let body = earlier_words(&question)?;
                let queued = told_as(&question).map(str::to_owned);
                let said = self.earlier_answer(&call.attention_id, &call.thread_id, &body);
                (said, queued)
            }
        };
        let gone = kind == "task"
            && state.as_deref() == Some("open")
            && self.sessions.on(&call.thread_id).is_none();
        if gone && !after_restart {
            return self.answered(message).await;
        }
        // Put in the queue before its telling was over, it waits there, or was read.
        let input_id = match queued {
            Some(input_id) => input_id,
            None => self.sessions.send(message).await?.input_id,
        };
        let waits = self.read(move |connection| waits_for_agent(connection, &input_id));
        if gone && waits.await? {
            self.reads_answer(&call.thread_id, true).await?;
        }
        Ok(())
    }
}
