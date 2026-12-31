//! A thread's agent session and its turns, and what the person answers an agent, of the `sessions` area
//! (packages/runtime/src/api/sessions.ts): starting and stopping it, interrupting, trying again and compacting, and its
//! requests and its questions answered.
//!
//! So far coordinators' and tasks' leads' sessions run here. A conflict a lead was resolving isn't handed over yet as it is
//! interrupted (apps/runtime/owedParts.json).

use althar_agents::connection::{Decided, FieldAnswer};
use althar_kit::errors::{ErrorCode as Code, PersonRequiredWhy};
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_coordinator::saying::is_unavailable;
use althar_rt_place::policy::permissions::Answer;
use althar_rt_place::policy::questions::{Answered as Question, QuestionAnswered};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::{Asked, NotStarted};
use althar_rt_sessions::turns::checkpoints::UndoError;
use althar_rt_store::decided_from::Sender;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workflow::changes::lead_stopped::{Stopped, StoppedOf};
use althar_rules::always::AlwaysScope;
use althar_wire::generated::{
    AlwaysScope as WireScope, AnswerPayload, AnswerPayloadDecision, AnswerQuestionPayload,
    ApiError, ClientRole, CompactContextPayload, InterruptPayload, StartSessionPayload,
    StopSessionPayload, TryAgainPayload, UndoTurnPayload, UndoTurnResult, UndoTurnResultMessage,
};
use althar_wire::server::{Answered, Failure};

use crate::Services;
use crate::commanded::Commanded;
use crate::errors::{act_failed, coded};

/// What an agent's session that didn't start, or that couldn't do what was asked, says.
pub fn session_failed(
    services: &Services,
    tag: &'static str,
) -> impl Fn(SessionError) -> Failure + use<> {
    let agents = services.agents.base.agents.clone();
    move |error| match error {
        SessionError::Act(error) => act_failed(tag)(error),
        SessionError::Failed(failed) => {
            let agent = agents.get(&failed.agent_id);
            let name = agent.map_or_else(|_| failed.agent_id.clone(), |agent| agent.name.clone());
            tracing::warn!(
                call = tag,
                agent = failed.agent_id,
                reason = failed.reason,
                "An agent couldn't start"
            );
            let words = format!("{name} couldn't start. {}", failed.summary);
            ApiError::new("SessionFailed", words.trim_end()).into()
        }
    }
}

/// The kind of client a call came over, which a decision keeps.
pub(crate) fn sender(role: &ClientRole) -> Sender {
    match role {
        ClientRole::Window => Sender::Window,
        ClientRole::PairedDevice => Sender::PairedDevice,
        ClientRole::Internal => Sender::Internal,
        ClientRole::Socket => Sender::Socket,
    }
}

/// Refuses what is asked of a thread whose agents this runtime doesn't run.
async fn run_here(services: &Services, thread_id: &str) -> Result<(), ActError> {
    if services.sessions.on(thread_id).is_some() {
        return Ok(());
    }
    let id = thread_id.to_owned();
    let read = (services.queries).read(Lane::Interactive, move |connection, _| {
        let kind = "SELECT kind FROM threads WHERE id = ?1";
        first(connection, kind, [&id], |row| row.get::<_, String>(0))
    });
    match read.await?.as_deref() {
        None | Some("coordinator" | "task") => Ok(()),
        Some(_) => Err(ActError::owed(
            "the sessions of a task's reviewers and helpers",
        )),
    }
}

/// `StartSession`.
pub async fn start_session(asked: Commanded<StartSessionPayload>) -> Answered<String> {
    let sessions = &asked.services.sessions;
    let given = &asked.payload;
    // Asked first: a start that isn't served says nothing in its thread.
    (sessions.may_run(&given.thread_id).await).map_err(asked.failed())?;
    let starts = Asked {
        thread_id: given.thread_id.clone(),
        agent_id: given.agent_id.clone(),
        model: given.model.clone(),
        effort: given.effort.clone(),
        account_id: None,
    };
    let NotStarted { error, said } = match sessions.start(starts.clone()).await {
        Ok(session_id) => return Ok(session_id),
        Err(failed) => failed,
    };
    // Any refusal is said in the thread, a model no longer offered included, so Try again starts it so again; that one runs
    // there already is none.
    let running = matches!(&error, SessionError::Act(ActError::Refused(code)) if **code == Code::SessionRunning);
    let summary = match &error {
        SessionError::Failed(failed) => Some(failed.summary.clone()),
        SessionError::Act(_) => None,
    };
    let failed = session_failed(&asked.services, asked.caller.rules.tag)(error);
    if !said && !running {
        let words = match &failed {
            Failure::Fail(error) => summary.unwrap_or_else(|| error.message.clone()),
            _ => summary.unwrap_or_default(),
        };
        sessions.say_unstarted(&starts, words).await;
    }
    Err(failed)
}

/// Lets go of a turn Althar asked of a task that waits for a place among the agents at work, where one does: it leaves Up next,
/// and what it would have said is read with its next turn. Whether one did.
async fn lets_go(services: &Services, thread_id: &str) -> Result<bool, ActError> {
    services.sessions.pause_goal(thread_id).await;
    let id = thread_id.to_owned();
    let task = (services.queries).read(Lane::Interactive, move |connection, _| {
        let task = "SELECT task_id FROM threads WHERE id = ?1";
        first(connection, task, [&id], |row| {
            row.get::<_, Option<String>>(0)
        })
    });
    let Some(task_id) = task.await?.flatten() else {
        return Ok(false);
    };
    let gone = (services.plans).lets_turns_go(&services.sessions, &task_id);
    Ok(gone.await? > 0)
}

/// `Interrupt`.
pub async fn interrupt(asked: Commanded<InterruptPayload>) -> Answered<()> {
    let thread_id = asked.payload.thread_id.as_str();
    let services = &asked.services;
    (run_here(services, thread_id).await).map_err(asked.failed())?;
    let lead = services.sessions.summary(thread_id);
    if lead.is_none_or(|lead| lead.turn_started_at.is_none())
        && (lets_go(services, thread_id).await).map_err(asked.failed())?
    {
        return Ok(());
    }
    // Its change is theirs first, so the turn's end asks its lead nothing again.
    let changes = &asked.services.changes;
    (changes.lead_stopped(StoppedOf::Thread(thread_id), Stopped::Interrupted)).await;
    let by = Some(TurnStopper::Person);
    let interrupted = asked.services.sessions.interrupt(thread_id, by, true);
    interrupted.await.map_err(asked.failed())
}

/// `StopSession`.
pub async fn stop_session(asked: Commanded<StopSessionPayload>) -> Answered<()> {
    let thread_id = asked.payload.thread_id.as_str();
    (run_here(&asked.services, thread_id).await).map_err(asked.failed())?;
    let stopped = asked.services.sessions.stop(thread_id, TurnStopper::Person);
    stopped.await.map_err(asked.failed())?;
    let changes = &asked.services.changes;
    (changes.lead_stopped(StoppedOf::Thread(thread_id), Stopped::Stopped)).await;
    Ok(())
}

/// `UndoTurn`: a turn of a task's, and the conversation after it. It starts nothing, so it is served wherever its lead runs.
pub async fn undo_turn(asked: Commanded<UndoTurnPayload>) -> Answered<UndoTurnResult> {
    let item_id = asked.payload.item_id.as_str();
    let said = asked.envelope("thread.undo_turn", fields! { "itemId" => item_id });
    let undone = asked.services.sessions.undo_turn(said, item_id).await;
    let undone = undone.map_err(|error| {
        asked.failed()(match error {
            UndoError::Act(error) => error,
            UndoError::Git(failed) => ReadError::from(failed).into(),
        })
    })?;
    let given = undone
        .messages
        .into_iter()
        .map(|one| UndoTurnResultMessage {
            text: one.text,
            links: one.links,
            pictures: one.pictures,
            files: one.files,
            ..Default::default()
        });
    Ok(UndoTurnResult {
        messages: given.collect(),
        prompt: undone.prompt,
        restored: undone.restored,
        ..Default::default()
    })
}

/// `TryAgain`.
pub async fn try_again(asked: Commanded<TryAgainPayload>) -> Answered<()> {
    let sessions = &asked.services.sessions;
    let thread_id = asked.payload.thread_id.as_str();
    let role = &asked.caller.identity.role;
    (sessions.may_run(thread_id).await).map_err(asked.failed())?;
    // What goes again at a press counts as the person's word: a socket tries again only a failed turn with none of theirs in
    // it or waiting.
    if sender(role) == Sender::Socket {
        let nothing = sessions.retries_nothing_of_theirs(thread_id).await;
        if !nothing.map_err(|error| asked.failed()(error.into()))? {
            let why = PersonRequiredWhy::Socket;
            return Err(Failure::Fail(coded(&Code::PersonRequired { why })));
        }
    }
    let by_person = matches!(role, ClientRole::Window | ClientRole::PairedDevice);
    let tried = sessions.try_again(thread_id, by_person).await;
    let tried = tried.map_err(session_failed(&asked.services, asked.caller.rules.tag))?;
    match tried {
        true => Ok(()),
        false => Err(Failure::Fail(coded(&Code::RetryRefused))),
    }
}

/// `CompactContext`.
pub async fn compact_context(asked: Commanded<CompactContextPayload>) -> Answered<()> {
    let thread_id = asked.payload.thread_id.as_str();
    let said = asked.envelope("thread.compact", fields! { "threadId" => thread_id });
    (run_here(&asked.services, thread_id).await).map_err(asked.failed())?;
    let compacted = asked.services.sessions.compact(said, thread_id);
    compacted.await.map_err(asked.failed())
}

/// `Answer`.
pub async fn answer(asked: Commanded<AnswerPayload>) -> Answered<()> {
    let given = &asked.payload;
    let payload = fields! {
        "attentionId" => given.attention_id.as_str(),
        "decision" => given.decision.as_str(),
        "reason" if given.reason.as_deref(),
        "always" if given.always.as_ref().map(|scope| scope.as_str()),
    };
    let always = match &given.always {
        None => None,
        Some(WireScope::Exact) => Some(AlwaysScope::Exact),
        Some(WireScope::Prefix) => Some(AlwaysScope::Prefix),
        Some(WireScope::Kind) => Some(AlwaysScope::Kind),
    };
    let answered = asked.services.permissions.answer(Answer {
        envelope: asked.envelope("attention.answer", payload),
        sender: Some(sender(&asked.caller.identity.role)),
        attention_id: given.attention_id.clone(),
        decision: match given.decision {
            AnswerPayloadDecision::Allow => Decided::Allow,
            AnswerPayloadDecision::Reject => Decided::Reject,
        },
        reason: given.reason.clone(),
        always,
    });
    answered.await.map_err(asked.failed())
}

/// What a question is on: whose thread, the automation it asks for, and whether it still waits.
struct AskedOn {
    task_id: Option<String>,
    coordinators: bool,
    automation: Option<String>,
    open: bool,
}

async fn asked_on(services: &Services, attention_id: &str) -> Result<Option<AskedOn>, ReadError> {
    let id = attention_id.to_owned();
    let read = (services.queries).read(Lane::Interactive, move |connection, _| {
        let on = "SELECT t.kind = 'coordinator', json_extract(q.payload, '$.automationId'), q.state = 'open', q.task_id
            FROM attention_requests q LEFT JOIN threads t ON t.id = q.thread_id WHERE q.id = ?1";
        first(connection, on, [&id], |row| {
            Ok(AskedOn {
                coordinators: row.get::<_, Option<bool>>(0)? == Some(true),
                automation: row.get(1)?,
                open: row.get(2)?,
                task_id: row.get(3)?,
            })
        })
    });
    read.await
}

/// `AnswerQuestion`: one whose agent has gone is answered all the same, and the one on its thread next is told. A task's lead
/// or reviewer carries on with the answer once it has a place among the agents at work here.
pub async fn answer_question(asked: Commanded<AnswerQuestionPayload>) -> Answered<()> {
    let services = &asked.services;
    let given = &asked.payload;
    let on = asked_on(services, &given.attention_id).await;
    let Some(on) = on.map_err(|error| asked.failed()(error.into()))? else {
        return Err(asked.failed()(
            ReadError::not_found("attention_request", &given.attention_id).into(),
        ));
    };
    // Althar asked, not the coordinator: "run it" runs the automation, which takes the question back; any other answer closes
    // it. A call already closed starts nothing.
    if let Some(automation_id) = &on.automation {
        if !on.open {
            return Ok(());
        }
        let runs = |next: &althar_wire::generated::FieldAnswer| {
            next.values.iter().any(|value| value == "run")
        };
        if given.answers.get("next").is_some_and(runs) {
            let running = Box::pin(services.automations.run_as_approved(automation_id));
            return running.await.map_err(asked.failed());
        }
    }
    let answers = serde_json::to_string(&given.answers).unwrap_or_default();
    let payload = fields! {
        "attentionId" => given.attention_id.as_str(),
        "answers" => Json::parse(&answers).unwrap_or(Json::Null),
    };
    let field = |(name, answer): (&String, &althar_wire::generated::FieldAnswer)| {
        let answer = FieldAnswer {
            values: answer.values.clone(),
            words: answer.words.clone(),
        };
        (name.clone(), answer)
    };
    let given = QuestionAnswered {
        envelope: asked.envelope("attention.answer_question", payload),
        sender: Some(sender(&asked.caller.identity.role)),
        attention_id: given.attention_id.clone(),
        answers: given.answers.iter().map(field).collect(),
    };
    if !on.coordinators {
        let answering = services.runs.answer_question(given);
        let answered = match &on.task_id {
            // In the task's turn: stopping it comes first, and the question is withdrawn, or after, and the agent the answer
            // started stops.
            Some(task_id) => {
                let course = services.checkouts.course();
                course.in_turn(task_id, answering).await
            }
            None => answering.await,
        };
        return answered.map_err(session_failed(services, asked.caller.rules.tag));
    }
    let answered = services.questions.answer(given);
    let answered = answered.await.map_err(asked.failed())?;
    let Question::ToTell(mut tell) = answered else {
        return Ok(());
    };
    if on.automation.is_some() {
        return Ok(());
    }
    // The coordinator that asked has gone: the answer is told to the one on its thread next.
    let coordinator = &services.coordinator;
    let (attention_id, thread_id) = (&asked.payload.attention_id, tell.thread_id.clone());
    let body = std::mem::take(&mut tell.body);
    let telling = coordinator.tell_answer(attention_id, &thread_id, &body);
    let told = (services.questions).tells(attention_id, *tell, telling, is_unavailable);
    told.await
        .map_err(session_failed(services, asked.caller.rules.tag))
}
