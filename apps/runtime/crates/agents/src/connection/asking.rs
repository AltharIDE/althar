//! What the agent asks and Althar answers: leave for an action, from the project's rules, and a question, from the
//! person. Each is dropped where the agent withdraws it or Althar cancels its turn.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use agent_client_protocol_schema::v1::{CreateElicitationRequest, RequestPermissionRequest};
use althar_kit::background::Scope;
use futures_util::future::BoxFuture;
use serde::Deserialize as _;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::client::{Answered, Client, Inbound, Pending, titled};
use super::events::{Decided, SessionEvent};
use super::permissions::{
    PermissionDecision, PermissionRequest, answer_for, permission_request, refusal_line,
    refusal_said,
};
use super::questions::{
    Question, QuestionAnswer, QuestionChoice, QuestionField, QuestionKind, question_fields,
};
use super::rpc::{Reply, invalid_params};
use crate::json::filled;
use crate::registry::REFUSAL_META;

/// A request answered with none of its options.
fn cancelled() -> Value {
    json!({ "outcome": { "outcome": "cancelled" } })
}

fn selected(option: &str) -> Value {
    json!({ "outcome": { "outcome": "selected", "optionId": option } })
}

/// What a caller's handler is to do, called as it is asked, so what an agent asks at once is heard in its order. None
/// where it panics.
fn called<T>(handler: impl FnOnce() -> BoxFuture<'static, T>) -> Option<BoxFuture<'static, T>> {
    catch_unwind(AssertUnwindSafe(handler)).ok()
}

impl Client {
    /// Waits for what a handler does as work of its own, so one that panics has done nothing, and one waited on no more
    /// is dropped. It may wait on the person, with nothing under way meanwhile: a loop, busy in no round.
    async fn done<T: Send + 'static>(
        &self,
        name: &'static str,
        doing: Option<BoxFuture<'static, T>>,
    ) -> Option<T> {
        let here = Scope::new();
        let doing = doing?;
        let (tell, told) = oneshot::channel();
        self.background.run(name, &here, |_| async move {
            let _ = tell.send(doing.await);
        });
        told.await.ok()
    }

    /// Decides a permission request through the caller. The request is dropped, answered `cancelled` and recorded as
    /// withdrawn, when the agent withdraws it or when Althar cancels the turn (ACP: a client that cancels a turn answers
    /// its pending requests itself).
    pub(super) fn answer_permission(
        self: &Arc<Self>,
        params: RequestPermissionRequest,
        reply: Reply,
    ) {
        let request = permission_request(params);
        let withdrawn = SessionEvent::PermissionWithdrawn {
            tool_call_id: request.tool_call_id.clone(),
        };
        let session = request.session_id.clone();
        let pending = Pending::new(Some((session.clone(), withdrawn)));
        self.waits(&session, &pending);
        let (client, dropped) = (self.clone(), pending.clone());
        reply.on_withdrawn(move |_| dropped.let_go(&client));

        let deciding = called(|| (self.on_permission)(request.clone()));
        let client = self.clone();
        let answering = async move {
            let answer = tokio::select! {
                biased;
                () = pending.dropped() => cancelled(),
                decided = client.done("a permission's decision", deciding) => {
                    // Nothing runs that Althar did not allow.
                    let decided = decided.unwrap_or_else(|| PermissionDecision {
                        decision: Decided::Reject,
                        reason: Some("Althar could not decide".to_owned()),
                        decided_by: None,
                    });
                    if pending.settle() {
                        client.answered(&request, &decided)
                    } else {
                        cancelled()
                    }
                }
            };
            client.waits_no_more(&session, &pending);
            reply.send(Ok(answer));
        };
        self.background
            .run("an agent's permission request", &self.work, |_| answering);
    }

    /// Records a decision in its session, and says it as the agent takes it.
    fn answered(&self, request: &PermissionRequest, decided: &PermissionDecision) -> Value {
        let chosen = answer_for(&request.options, decided.decision, &self.permissions);
        let rejects = decided.decision == Decided::Reject;
        let said = rejects.then(|| refusal_said(&request.title, decided));
        // Said with the refusal where the agent reads it there, so no turn of its own follows the reply (ADR-071); else
        // after.
        let in_band =
            rejects && !chosen.stops_turn && self.permissions.reason_in_band == Some(true);
        let explain = !in_band && (chosen.stops_turn || decided.decided_by.is_some());
        let answered = Answered {
            event: SessionEvent::PermissionAnswered {
                tool_call_id: request.tool_call_id.clone(),
                decision: decided.decision,
                option_id: chosen.option_id.clone(),
                scope: chosen.scope,
                stops_turn: chosen.stops_turn,
            },
            allowed: !rejects,
            resume_with: said.clone().filter(|_| explain),
            refused_because: said.clone(),
            refusal: rejects.then(|| refusal_line(&request.title, decided)),
            stops: explain && chosen.stops_turn,
        };
        self.receive(&request.session_id, Inbound::Answered(Box::new(answered)));
        let Some(option) = chosen.option_id else {
            return cancelled();
        };
        let mut answer = selected(&option);
        if let (true, Some(said)) = (in_band, said) {
            answer["_meta"] = json!({ REFUSAL_META: said });
        }
        answer
    }

    /// Asks the person through the caller. The question is dropped, and answered `cancel`, when the agent withdraws it or
    /// Althar cancels the turn, as a permission request is. The agent going is not the agent withdrawing it: the question
    /// still waits, and the caller lets it go when the session ends (ADR-021).
    pub(super) fn ask_question(self: &Arc<Self>, params: &Value, reply: Reply) {
        if let Err(error) = CreateElicitationRequest::deserialize(params) {
            return reply.send(Err(invalid_params(&error.to_string())));
        }
        let get = |key: &str| params.get(key);
        let form = get("mode").and_then(Value::as_str) == Some("form");
        if self.on_question.is_none() || !form || get("requestedSchema").is_none() {
            return reply.send(Ok(json!({ "action": "cancel" })));
        }
        let message = get("message").and_then(Value::as_str).unwrap_or_default();
        let of = |key: &str| get(key).and_then(Value::as_str).map(str::to_owned);
        let question = Question {
            session_id: of("sessionId"),
            tool_call_id: of("toolCallId"),
            message: message.to_owned(),
            fields: question_fields(get("requestedSchema"), message),
            said: None,
        };
        self.asks(question, reply, |answer| {
            serde_json::to_value(answer).unwrap_or_default()
        });
    }

    /// A permission request that is the model asking the person (the registry's `questions`: Antigravity's
    /// `interaction_` tool calls, one option for each answer, all `allow_once`): a question of one choice, never the
    /// rules', as the rules would allow the first answer. With no one to ask, it is cancelled.
    pub(super) fn ask_choice(self: &Arc<Self>, params: RequestPermissionRequest, reply: Reply) {
        if self.on_question.is_none() {
            return reply.send(Ok(cancelled()));
        }
        let (session, call) = (params.session_id.to_string(), params.tool_call);
        let tool_call_id = call.tool_call_id.to_string();
        let known = self.known(&session, &tool_call_id);
        let asking = titled(call.fields.title.as_deref())
            .or_else(|| titled(known?.title.as_deref()))
            .unwrap_or_else(|| "The agent asks you to choose.".to_owned());
        let offered = params.options.iter().map(|option| QuestionChoice {
            value: option.option_id.to_string(),
            label: option.name.clone(),
            note: None,
        });
        let field = QuestionField {
            id: "answer".to_owned(),
            question: asking.clone(),
            header: None,
            required: true,
            words_field: None,
            kind: QuestionKind::Choice,
            options: offered.collect(),
            multiple: false,
        };
        let question = Question {
            session_id: Some(session),
            tool_call_id: Some(tool_call_id),
            message: asking,
            fields: vec![field],
            said: None,
        };
        let options = params.options;
        self.asks(question, reply, move |answer| {
            let chosen = match &answer {
                QuestionAnswer::Accept { content } => filled(content.get("answer")),
                _ => None,
            };
            let offered = |id: &&str| options.iter().any(|one| *one.option_id.0 == **id);
            chosen.filter(offered).map_or_else(cancelled, selected)
        });
    }

    /// Asks the person, until the agent withdraws the question; `answered` says their answer as the agent takes it. A
    /// cancel where no one could.
    fn asks(
        self: &Arc<Self>,
        mut question: Question,
        reply: Reply,
        answered: impl FnOnce(QuestionAnswer) -> Value + Send + 'static,
    ) {
        let Some(ask) = self.on_question.clone() else {
            return;
        };
        let session = question.session_id.clone();
        question.said = session.as_deref().and_then(|id| self.said_before(id));
        let pending = Pending::new(None);
        if let Some(session) = &session {
            self.waits(session, &pending);
        }
        let (client, dropped) = (self.clone(), pending.clone());
        reply.on_withdrawn(move |closing| {
            // The connection closing withdraws every request still open on it, before the agent could say anything.
            if !closing {
                dropped.let_go(&client);
            }
        });
        let asking = called(|| ask(question));
        let client = self.clone();
        let waiting = async move {
            let answer = tokio::select! {
                biased;
                () = pending.dropped() => None,
                answer = client.done("a question's answer", asking) => answer,
            };
            if let Some(session) = &session {
                client.waits_no_more(session, &pending);
            }
            reply.send(Ok(answered(answer.unwrap_or(QuestionAnswer::Cancel))));
        };
        self.background
            .run("an agent's question", &self.asking, |_| waiting);
    }
}
