//! Questions an agent asks the person (packages/runtime/src/policy/permissions/questions.ts; DEV-13), such as Claude
//! Code's AskUserQuestion. A question is the thread's, not the session's: it is recorded as a call waiting on the person
//! and as an item of the thread, and it waits until the person answers. While the agent that asked is still waiting, the
//! answer goes straight back to it. If its session has gone meanwhile (Althar restarted, the agent went, another took the
//! thread over) the question stays, and its answer is told to whichever agent is on the thread next. It is withdrawn only
//! when the agent takes it back, its turn is stopped, or its task is stopped or abandoned.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::{
    Asks, FieldAnswer, Question, QuestionAnswer, QuestionField, QuestionKind, answer_words,
    question_content, takes_words,
};
use althar_domain::{AggregateType, ProviderSessionState, ThreadItemKind, kinds};
use althar_kit::background::{Background, Scope};
use althar_kit::errors::ErrorCode;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::types::Value;
use althar_record::states::attention::open_attention;
use althar_record::{Envelope, Fact, Ledger, Writing, fields, set};
use althar_rt_store::decided_from::{DecidedFrom, Sender};
use althar_rt_store::follow_ups::{CallClosed, End, FollowUps, Outcome, Owed};
use althar_rt_store::items::{At, Content, add_item, update_item};
use althar_rt_store::live::{CallOpened, LiveEvent};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Live, ReadError, content};
use althar_rules::questions::{headline_of, reason_of};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

use super::answers::earlier_words;
use super::permissions::kept::{self, By};
use super::permissions::sessions::state_of;
use super::permissions::{Release, move_session, release_session};

/// Where a question comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskContext {
    pub project_id: String,
    pub thread_id: String,
    /// The task the session works on; none for the coordinator.
    pub task_id: Option<String>,
    /// The provider session's row id.
    pub session_id: String,
}

/// The person's answer, field by field.
#[derive(Clone, Debug)]
pub struct QuestionAnswered {
    pub envelope: Envelope,
    /// The client it came over, which its decision keeps.
    pub sender: Option<Sender>,
    pub attention_id: String,
    pub answers: BTreeMap<String, FieldAnswer>,
}

/// What answering came to.
#[derive(Debug)]
pub enum Answered {
    /// Told to the agent waiting on it, or told already.
    Told,
    /// To be told once there is a place among the agents at work here: nothing more to do now either way.
    Kept,
    /// To be told to the agent on the thread next.
    ToTell(Box<ToTell>),
}

/// An answer whose agent has gone, for the one on its thread next.
#[derive(Debug)]
pub struct ToTell {
    pub thread_id: String,
    pub task_id: Option<String>,
    pub project_id: String,
    pub body: String,
    /// The telling, owed with the answer until it is over ([`Questions::tells`]); none where nobody is told, as of a question
    /// of Althar's own.
    pub(super) owed: Option<Owed>,
}

struct Waiting {
    session_id: String,
    question: Question,
    tell: oneshot::Sender<QuestionAnswer>,
}

pub(super) struct Shared {
    pub(super) ledger: Ledger,
    instance: Instance,
    live: Live,
    pub(super) follow_ups: FollowUps,
    background: Background,
    scope: Scope,
    /// The runtime's threads, which a question let go of is withdrawn on.
    handle: Handle,
    /// The questions an agent still waits on, by their calls. One that isn't here is withdrawn by nobody on the way out:
    /// it was answered, or its session went and it stays for the person.
    waiting: Mutex<BTreeMap<String, Waiting>>,
}

/// Every session's questions. Cloning it shares it.
#[derive(Clone)]
pub struct Questions {
    pub(super) shared: Arc<Shared>,
}

/// The question in a line, for the call's title: what it asks first, as a headline. An agent asking several at once says
/// little in its message ("Please answer the following questions."), so the first question names them.
pub fn question_title(message: &str, fields: &[QuestionField]) -> String {
    headline_of(fields.first().map_or(message, |field| &field.question))
}

/// A question's call changed (answered, withdrawn): its thread item, which shows it, is read again by every window showing
/// the thread. Nothing for a call that isn't a question.
pub fn touch_question(writing: &Writing<'_>, attention_id: &str) -> Result<(), ActError> {
    let item: Option<(String, String, String)> = writing.read(|connection| {
        first(
            connection,
            "SELECT a.project_id, i.id AS item_id, i.content FROM attention_requests a
      JOIN thread_items i ON i.subject_id = a.id AND i.kind = 'question'
      WHERE a.id = ?1 AND a.kind = 'question'",
            [attention_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(ActError::from)
    })?;
    let Some((project_id, item_id, kept)) = item else {
        return Ok(());
    };
    let content =
        Content::read(ThreadItemKind::Question, &kept).unwrap_or_else(|| content!(Question;));
    update_item(writing, &project_id, &item_id, &content)?;
    Ok(())
}

/// What a question's fields are, as its call keeps them.
pub(super) fn fields_of(payload: &Json) -> Result<Vec<QuestionField>, ActError> {
    let kept = payload.get("fields").unwrap_or(&Json::Null).text();
    serde_json::from_str(&kept).map_err(|error| {
        ActError::Read(ReadError::Unreadable {
            what: "a question's fields".to_owned(),
            reason: error.to_string(),
        })
    })
}

fn json(value: &impl serde::Serialize) -> Json {
    serde_json::to_value(value).map_or(Json::Null, Json::from)
}

/// Only what it asks, and every question it asks answered: an option picked, or words where words are taken.
fn answers_to(
    fields: &[QuestionField],
    given: &BTreeMap<String, FieldAnswer>,
) -> Result<Vec<(String, FieldAnswer)>, ActError> {
    let mut answers = Vec::new();
    for field in fields {
        let said = given.get(&field.id);
        let offered = |value: &&String| field.options.iter().any(|option| option.value == **value);
        let values = said.map_or(&[][..], |said| &said.values);
        // Each option picked counts once, however often it was sent.
        let mut picked: Vec<String> = Vec::new();
        for value in values.iter().filter(offered) {
            if (field.multiple || picked.is_empty()) && !picked.contains(value) {
                picked.push(value.clone());
            }
        }
        let written = said
            .filter(|_| takes_words(field))
            .and_then(|said| said.words.as_deref())
            .map_or("", js::trim);
        // A number asked for is a number: other words would reach the agent as nothing.
        let is_number = || althar_agents::json::number_in(written).is_some_and(f64::is_finite);
        let words = if field.kind == QuestionKind::Number && !is_number() {
            ""
        } else {
            written
        };
        if picked.is_empty() && words.is_empty() {
            return Err(ErrorCode::QuestionUnanswered.into());
        }
        let answer = FieldAnswer {
            values: picked,
            words: (!words.is_empty()).then(|| words.to_owned()),
        };
        answers.push((field.id.clone(), answer));
    }
    Ok(answers)
}

fn or_null(text: Option<String>) -> Value {
    text.map_or(Value::Null, Value::Text)
}

/// A question from the moment it is asked until its agent has the answer: let go of before then, it is withdrawn.
struct Held {
    shared: Arc<Shared>,
    context: AskContext,
    attention_id: String,
}

impl Drop for Held {
    fn drop(&mut self) {
        // Answered, or its session went: nothing withdraws it.
        if self.shared.waiting().remove(&self.attention_id).is_none() {
            return;
        }
        let (shared, context) = (self.shared.clone(), self.context.clone());
        let attention_id = self.attention_id.clone();
        let withdraw = async move { shared.withdraw(context, attention_id).await };
        // Whoever let go of it may be anywhere, so the runtime's threads do it.
        let _on = self.shared.handle.enter();
        let Self { shared, .. } = self;
        (shared.background).fork("Questions.withdraw", &shared.scope, withdraw);
    }
}

impl Questions {
    /// With nobody asking yet. It must be made within a tokio runtime.
    pub fn new(
        ledger: Ledger,
        instance: Instance,
        live: Live,
        follow_ups: FollowUps,
        background: Background,
        scope: Scope,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                ledger,
                instance,
                live,
                follow_ups,
                background,
                scope,
                handle: Handle::current(),
                waiting: Mutex::default(),
            }),
        }
    }

    /// How an agent's connection asks, for a session's questions (`Asks`). Where its session is let go of first, the agent is
    /// told nothing until its turn is: told that no one answered, it would carry on, and end a turn that was stopped.
    pub fn asks(&self, context: AskContext) -> Asks {
        let questions = self.clone();
        Arc::new(move |question: Question| {
            let (questions, context) = (questions.clone(), context.clone());
            Box::pin(async move {
                let answer = questions.ask(context, question).await;
                match answer {
                    Some(answer) => answer,
                    None => std::future::pending().await,
                }
            })
        })
    }

    /// Asks the person: the connection's `on_question`. None where its session went meanwhile, which leaves it open for the
    /// person. Let go of before it is answered, as where its turn is stopped, it is withdrawn.
    pub async fn ask(&self, context: AskContext, question: Question) -> Option<QuestionAnswer> {
        // A form with nothing Althar can ask has nothing for the person to answer.
        if question.fields.is_empty() {
            return Some(QuestionAnswer::Cancel);
        }
        let shared = &self.shared;
        // A question Althar couldn't record is answered as one no one could: the agent carries on.
        let failed = |error: ActError| {
            tracing::error!(error = %error, "Could not ask the person a question");
            Some(QuestionAnswer::Cancel)
        };
        let attention_id = match shared.ledger.making().id::<kinds::AttentionRequest>() {
            Ok(id) => id,
            Err(error) => return failed(error.into()),
        };
        let (tell, told) = oneshot::channel();
        let waiting = Waiting {
            session_id: context.session_id.clone(),
            question: question.clone(),
            tell,
        };
        // Held before its call can be read, so an answer to it finds it.
        shared.waiting().insert(attention_id.clone(), waiting);
        let _held = Held {
            shared: shared.clone(),
            context: context.clone(),
            attention_id: attention_id.clone(),
        };
        let title = question_title(&question.message, &question.fields);
        let (instance, of, id) = (
            shared.instance.clone(),
            context.clone(),
            attention_id.clone(),
        );
        let opened = (shared.ledger)
            .write(None, move |writing| {
                open(writing, &instance, &of, &id, &question)
            })
            .await;
        if let Err(error) = opened {
            shared.waiting().remove(&attention_id);
            return failed(error);
        }
        shared.live.tell(LiveEvent::AttentionNeeded(CallOpened {
            thread_id: context.thread_id,
            attention_id,
            title,
            reason: "The agent asks.".to_owned(),
        }));
        told.await.ok()
    }

    /// The person's answer; its decision keeps the client it came over and the envelope's device.
    pub async fn answer(&self, given: QuestionAnswered) -> Result<Answered, ActError> {
        let answering = self.answer_placed(given, |_| Ok(Some(())));
        Ok(answering.await?.0)
    }

    /// The person's answer, told now where `places` finds the agent a place to carry on in, in the transaction that keeps the
    /// answer; else kept, not told yet, until there is one (packages/runtime/src/workflow/busy/busy.ts).
    pub async fn answer_placed<T: Send + 'static>(
        &self,
        given: QuestionAnswered,
        places: impl FnOnce(&Writing<'_>) -> Result<Option<T>, ActError> + Send + 'static,
    ) -> Result<(Answered, Option<T>), ActError> {
        let shared = &self.shared;
        let attention_id = given.attention_id.clone();
        let follow_ups = shared.follow_ups.clone();
        let (kept, owed, place) = (shared.ledger)
            .write(Some(kept::cause_of(&given.envelope)), move |writing| {
                let place = places(writing)?;
                let (kept, owed) = answered(writing, &follow_ups, (&given, place.is_none()))?;
                Ok::<_, ActError>((kept, owed, place))
            })
            .await?;
        shared.live.tell(LiveEvent::AttentionClosed(CallClosed {
            thread_id: kept.thread_id(),
            attention_id: attention_id.clone(),
            outcome: Outcome::Answered,
            set_aside: None,
        }));
        // Kept, the agent waiting on it waits on, until there is a place for it to carry on.
        if place.is_none() {
            return Ok((Answered::Kept, None));
        }
        Ok((shared.told(&attention_id, kept, owed)?, place))
    }

    /// Tells an answer that was kept: to the agent waiting on it, or, gone, as what is told to the one on its thread next.
    /// One told already, or gone, is told as nothing.
    pub async fn tell(&self, attention_id: &str) -> Result<Answered, ActError> {
        let (id, follow_ups) = (attention_id.to_owned(), self.shared.follow_ups.clone());
        let kept = (self.shared.ledger)
            .write(None, move |writing| {
                let Some((state, mut kept)) = question(writing, &id)? else {
                    return Ok(None);
                };
                if state != "answered" || kept.payload.get("waitsForPlace").is_none() {
                    return Ok(None);
                }
                let owed = kept.owes(writing, &follow_ups, &id)?;
                kept.payload.remove("waitsForPlace");
                kept.payload.set_before("telling", owed.id(), &[]);
                let set = set!("attention_requests"; "payload" => kept.payload.text());
                writing.change(&id, &set)?;
                Ok::<_, ActError>(Some((kept, owed)))
            })
            .await?;
        match kept {
            None => Ok(Answered::Told),
            Some((kept, owed)) => self.shared.told(attention_id, kept, Some(owed)),
        }
    }

    /// A session has gone: what it asked stays open for the person, and is told to the agent on the thread next; it waits
    /// no longer on the session, so it is at work until it ends. Nothing where it asked nothing.
    pub async fn release(&self, session_id: &str) {
        let asked = {
            let mut waiting = self.shared.waiting();
            let before = waiting.len();
            waiting.retain(|_, one| one.session_id != session_id);
            before != waiting.len()
        };
        if !asked {
            return;
        }
        let of = session_id.to_owned();
        let released = (self.shared.ledger)
            .write(None, move |writing| {
                release_session(writing, &of, Release::ButQuestions)
            })
            .await;
        if let Err(error) = released {
            tracing::warn!(error = %error, "Could not put a session its questions held back to work");
        }
    }
}

/// Records a question: its item in the thread, its call, and its session as waiting on it.
fn open(
    writing: &Writing<'_>,
    instance: &Instance,
    context: &AskContext,
    attention_id: &str,
    question: &Question,
) -> Result<(), ActError> {
    let at = At {
        project_id: context.project_id.clone(),
        thread_id: context.thread_id.clone(),
        session_id: Some(context.session_id.clone()),
        delivery_id: None,
    };
    let asks = json(&question.fields);
    let item = content!(Question;
        "attentionId" => attention_id,
        "message" => question.message.as_str(),
        "toolCallId" => question.tool_call_id.as_deref(),
        "fields" => asks.clone(),
    );
    let item = add_item(writing, &at, &item)?;
    let mut asked = vec![question.message.as_str()];
    asked.extend(question.fields.iter().map(|field| field.question.as_str()));
    let payload = fields! {
        "threadId" => context.thread_id.as_str(),
        "sessionId" => context.session_id.as_str(),
        "itemId" => item.id,
        "toolCallId" => question.tool_call_id.as_deref(),
        "message" => question.message.as_str(),
        "fields" => asks,
        "why" if reason_of(question.said.as_deref(), &asked),
    };
    let session_id = Some(context.session_id.clone()).filter(|id| !id.is_empty());
    let columns = set!("attention_requests";
        "id" => attention_id.to_owned(),
        "project_id" => context.project_id.clone(),
        "task_id" => or_null(context.task_id.clone()),
        "kind" => "question".to_owned(),
        "addressee_actor_id" => instance.person_id.clone(),
        "payload" => payload.text(),
        // Its payload keeps them too, for a release (migration 0110).
        "thread_id" => context.thread_id.clone(),
        "provider_session_id" => or_null(session_id),
        "created_at" => writing.timestamp()?,
    );
    open_attention(writing, columns, "Questions.ask")?;
    let title = question_title(&question.message, &question.fields);
    kept::said_of_call(
        writing,
        &context.project_id,
        attention_id,
        (1, "attention_request.opened"),
        Some(fields! { "question" => title }),
        By {
            actor_id: &instance.system_id,
            command_id: None,
        },
    )?;
    if state_of(writing, &context.session_id)?.as_deref() == Some("active") {
        let set = set!("provider_sessions";);
        let to = ProviderSessionState::WaitingApproval;
        move_session(writing, &context.session_id, to, set, "Questions.ask")?;
    }
    Ok(())
}

/// A question's call as it is kept.
struct Kept {
    project_id: String,
    task_id: Option<String>,
    payload: Json,
}

impl Kept {
    fn thread_id(&self) -> String {
        (self.payload.text_of("threadId").unwrap_or_default()).to_owned()
    }

    /// Its answer's telling, owed in the transaction that writes it.
    fn owes(
        &self,
        writing: &Writing<'_>,
        follow_ups: &FollowUps,
        attention_id: &str,
    ) -> Result<Owed, ActError> {
        let end = End::AttentionClosed(CallClosed {
            thread_id: self.thread_id(),
            attention_id: attention_id.to_owned(),
            outcome: Outcome::Answered,
            set_aside: None,
        });
        Ok(follow_ups.owe(writing, &self.project_id, end)?)
    }
}

/// Where a question stands, and what it keeps; none where there is no question of that id.
fn question(writing: &Writing<'_>, attention_id: &str) -> Result<Option<(String, Kept)>, ActError> {
    let row: Option<(String, Option<String>, String, String)> = writing.read(|connection| {
        first(
            connection,
            "SELECT project_id, task_id, payload, state FROM attention_requests WHERE id = ?1 AND kind = 'question'",
            [attention_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .map_err(ActError::from)
    })?;
    Ok(row.map(|(project_id, task_id, payload, state)| {
        let kept = Kept {
            project_id,
            task_id,
            payload: Json::parse(&payload).unwrap_or(Json::Null),
        };
        (state, kept)
    }))
}

/// Keeps the person's answer: its call closed, the decision theirs, and its session back at work. The agent that asked may
/// have gone: that the one on its thread next is told is owed with it, as nobody can give it again. One kept is owed once it
/// is told ([`Questions::tell`]), and Althar's own question is told to nobody.
fn answered(
    writing: &Writing<'_>,
    follow_ups: &FollowUps,
    (given, keep): (&QuestionAnswered, bool),
) -> Result<(Kept, Option<Owed>), ActError> {
    let id = &given.attention_id;
    let (state, mut kept) =
        question(writing, id)?.ok_or_else(|| ActError::not_found("attention_request", id))?;
    if state != "open" {
        return Err(ErrorCode::AttentionClosed.into());
    }
    let fields = fields_of(&kept.payload)?;
    let answers = answers_to(&fields, &given.answers)?;
    let words = answer_words(&fields, &answers.iter().cloned().collect()).join("\n");
    let said = answers.iter().map(|(id, said)| (id.clone(), json(said)));
    let said = Json::Fields(said.collect());
    let envelope = &given.envelope;
    let by = By {
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    };
    let project_id = kept.project_id.clone();
    let tells = !keep && kept.payload.text_of("automationId").is_none();
    let mut owed = None;
    writing.once(envelope, Some(&project_id), || {
        let at = writing.timestamp()?;
        if tells {
            owed = Some(kept.owes(writing, follow_ups, id)?);
        }
        let payload = &mut kept.payload;
        payload.set_before("answers", said.clone(), &[]);
        let mut stored = payload.clone();
        if keep {
            stored.set_before("waitsForPlace", at.as_str(), &[]);
        }
        if let Some(owed) = &owed {
            stored.set_before("telling", owed.id(), &[]);
        }
        let set = set!("attention_requests";
            "answered_at" => at.clone(),
            "payload" => stored.text(),
        );
        let what = Some(fields! { "answers" => said.clone() });
        kept::answered(
            writing,
            &project_id,
            id,
            "Questions.answer",
            (set, what),
            by,
        )?;
        let decision_id = writing.id::<kinds::Decision>()?;
        let from = DecidedFrom::of(given.sender, envelope);
        writing.insert(&set!("decisions";
            "id" => decision_id.clone(),
            "project_id" => project_id.clone(),
            "attention_request_id" => id.clone(),
            "outcome" => "answer".to_owned(),
            "reason" => words,
            "decided_by_actor_id" => envelope.actor_id.clone(),
            "sender_kind" => from.sender_kind.to_owned(),
            "sender_device_id" => or_null(from.sender_device_id),
            "decided_at" => at,
        ))?;
        writing.record(&Fact {
            project_id: Some(&project_id),
            aggregate_type: AggregateType::Decision,
            aggregate_id: &decision_id,
            revision: 1,
            kind: "decision.made",
            payload: fields! { "answers" => said.clone() },
            actor_id: &envelope.actor_id,
            command_id: Some(&envelope.command_id),
        })?;
        touch_question(writing, id)?;
        let session_id = payload.text_of("sessionId").unwrap_or_default().to_owned();
        release_session(writing, &session_id, Release::Everything)
    })?;
    Ok((kept, owed))
}

impl Shared {
    fn waiting(&self) -> MutexGuard<'_, BTreeMap<String, Waiting>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the agent waiting on an answer, unless its session went meanwhile; then what its thread is told next.
    fn told(
        &self,
        attention_id: &str,
        kept: Kept,
        owed: Option<Owed>,
    ) -> Result<Answered, ActError> {
        let answers = answers_in(&kept.payload);
        let waiting = self.waiting().remove(attention_id);
        let reached = waiting.is_some_and(|waiting| {
            let content = question_content(&waiting.question, &answers);
            (waiting.tell.send(QuestionAnswer::Accept { content })).is_ok()
        });
        if reached {
            if let Some(owed) = owed {
                self.follow_ups.forgo(owed);
            }
            return Ok(Answered::Told);
        }
        Ok(Answered::ToTell(Box::new(ToTell {
            thread_id: kept.thread_id(),
            body: earlier_words(&kept.payload)?,
            task_id: kept.task_id,
            project_id: kept.project_id,
            owed,
        })))
    }

    /// Withdraws a question still open: the agent took it back, or its turn was stopped.
    async fn withdraw(&self, context: AskContext, attention_id: String) {
        let (system_id, id) = (self.instance.system_id.clone(), attention_id.clone());
        let of = context.clone();
        let withdrawn = (self.ledger)
            .write(None, move |writing| {
                let Some((state, mut payload)) = kept::call(writing, &id)? else {
                    return Ok(false);
                };
                if state != "open" {
                    return Ok(false);
                }
                payload.set_before("withdrawn", "turn", &[]);
                let set = set!("attention_requests"; "payload" => payload.text());
                let by = "Questions.withdraw";
                kept::withdrawn(writing, &of.project_id, &id, by, set, &system_id)?;
                touch_question(writing, &id)?;
                release_session(writing, &of.session_id, Release::Everything)?;
                Ok::<_, ActError>(true)
            })
            .await;
        match withdrawn {
            Ok(false) => {}
            Ok(true) => self.live.tell(LiveEvent::AttentionClosed(CallClosed {
                thread_id: context.thread_id,
                attention_id,
                outcome: Outcome::Withdrawn,
                set_aside: None,
            })),
            Err(error) => {
                tracing::error!(error = %error, "Could not withdraw an agent's question");
            }
        }
    }
}

/// The person's answers, as a question's call keeps them.
pub(super) fn answers_in(payload: &Json) -> BTreeMap<String, FieldAnswer> {
    let answers = payload.get("answers").unwrap_or(&Json::Null).text();
    serde_json::from_str(&answers).unwrap_or_default()
}
