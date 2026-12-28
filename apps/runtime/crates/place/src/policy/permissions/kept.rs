//! What of a request the record keeps: the request, the decision with what was sent to its agent, and its calls' ends,
//! each with its fact, in the transaction that makes it.

use althar_agents::connection::{Decided, PermissionDecision, answer_for};
use althar_domain::{AggregateType, AttentionState, kinds};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::types::Value;
use althar_record::states::Move;
use althar_record::states::attention::move_attention;
use althar_record::{Cause, Envelope, Fact, Set, Writing, fields, set};
use althar_rt_store::ActError;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_store::reads::first;
use althar_rules::always::{AlwaysRule, TallyKind};

use super::Shared;
use super::asked::{Asked, Cited, json, word};

/// A decision, and what it is recorded with.
pub(super) struct Deciding<'a> {
    pub decision: &'a PermissionDecision,
    pub actor_id: &'a str,
    pub command_id: Option<&'a str>,
    pub cited: Option<&'a Cited>,
    /// The rule the person's "always" answer kept.
    pub saved: Option<&'a AlwaysRule>,
    /// What an ask or a refusal is counted as; none for what went ahead by itself.
    pub kind: Option<TallyKind>,
    /// Whether it was the person's answer to an ask.
    pub asked: bool,
    /// Where the person's answer came from; Althar's own for what it decided.
    pub from: DecidedFrom,
    /// What the session's guard lets past once it is kept, as `Shared::pass_for` says.
    pub pass: Option<String>,
}

impl<'a> Deciding<'a> {
    /// A decision of `actor_id`'s, from no client.
    pub fn by(actor_id: &'a str, decision: &'a PermissionDecision) -> Self {
        Self {
            decision,
            actor_id,
            command_id: None,
            cited: None,
            saved: None,
            kind: None,
            asked: false,
            from: DecidedFrom::althar(),
            pass: None,
        }
    }
}

fn or_null(text: Option<String>) -> Value {
    text.map_or(Value::Null, Value::Text)
}

/// The name a decision is written by.
pub(super) fn outcome(decided: Decided) -> &'static str {
    match decided {
        Decided::Allow => "allow",
        Decided::Reject => "reject",
    }
}

/// Where a call stands, and what it keeps; none where there is none of that id.
pub(crate) fn call(
    writing: &Writing<'_>,
    attention_id: &str,
) -> Result<Option<(String, Json)>, ActError> {
    let kept: Option<(String, String)> = writing.read(|connection| {
        first(
            connection,
            "SELECT state, payload FROM attention_requests WHERE id = ?1",
            [attention_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    Ok(kept.map(|(state, payload)| (state, Json::parse(&payload).unwrap_or(Json::Null))))
}

/// What a call keeps, where it is still open; refused, as too late, where it isn't.
pub(crate) fn open_call(writing: &Writing<'_>, attention_id: &str) -> Result<Json, ActError> {
    match call(writing, attention_id)? {
        Some((state, payload)) if state == "open" => Ok(payload),
        _ => Err(ErrorCode::AttentionClosed.into()),
    }
}

/// Whether a call is still open.
pub(crate) fn is_open(writing: &Writing<'_>, attention_id: &str) -> Result<bool, ActError> {
    Ok(call(writing, attention_id)?.is_some_and(|(state, _)| state == "open"))
}

/// Who a fact is by, and the command it answers.
#[derive(Clone, Copy)]
pub(crate) struct By<'a> {
    pub actor_id: &'a str,
    pub command_id: Option<&'a str>,
}

/// Says what became of a call.
pub(crate) fn said_of_call(
    writing: &Writing<'_>,
    project_id: &str,
    attention_id: &str,
    (revision, kind): (i64, &'static str),
    payload: Option<Json>,
    by: By<'_>,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::AttentionRequest,
        aggregate_id: attention_id,
        revision,
        kind,
        payload: payload.unwrap_or_else(|| Json::Fields(Vec::new())),
        actor_id: by.actor_id,
        command_id: by.command_id,
    })?;
    Ok(())
}

/// Closes a call as answered, and says so.
pub(crate) fn answered(
    writing: &Writing<'_>,
    project_id: &str,
    attention_id: &str,
    mover: &'static str,
    (set, payload): (Set, Option<Json>),
    by: By<'_>,
) -> Result<(), ActError> {
    let revision = move_attention(
        writing,
        attention_id,
        Move {
            to: AttentionState::Answered,
            set,
            by: mover,
        },
    )?;
    let kind = "attention_request.answered";
    said_of_call(
        writing,
        project_id,
        attention_id,
        (revision, kind),
        payload,
        by,
    )
}

/// Closes a call as withdrawn, and says so.
pub(crate) fn withdrawn(
    writing: &Writing<'_>,
    project_id: &str,
    attention_id: &str,
    mover: &'static str,
    set: Set,
    actor_id: &str,
) -> Result<(), ActError> {
    let revision = move_attention(
        writing,
        attention_id,
        Move {
            to: AttentionState::Withdrawn,
            set,
            by: mover,
        },
    )?;
    let kind = "attention_request.withdrawn";
    let by = By {
        actor_id,
        command_id: None,
    };
    said_of_call(
        writing,
        project_id,
        attention_id,
        (revision, kind),
        None,
        by,
    )
}

/// Moves a request, and says so, with what `payload` says of it.
pub(super) fn move_request(
    writing: &Writing<'_>,
    project_id: &str,
    request_id: &str,
    (state, kind): (&str, &'static str),
    payload: Option<Json>,
    actor_id: &str,
) -> Result<(), ActError> {
    let revision = writing.change(
        request_id,
        &set!("permission_requests"; "state" => state.to_owned()),
    )?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::PermissionRequest,
        aggregate_id: request_id,
        revision,
        kind,
        payload: payload.unwrap_or_else(|| Json::Fields(Vec::new())),
        actor_id,
        command_id: None,
    })?;
    Ok(())
}

impl Shared {
    /// Records a decision: what was sent to the agent, who made it and by which rules, and the request decided. The pass
    /// for what the person allowed is written once it is all kept.
    pub(super) fn record(
        &self,
        writing: &Writing<'_>,
        asked: &Asked,
        deciding: Deciding<'_>,
    ) -> Result<(), ActError> {
        let context = &asked.context;
        let decided = deciding.decision;
        let answer = answer_for(&asked.request.options, decided.decision, &context.meanings);
        let id = writing.id::<kinds::Decision>()?;
        // What it is counted as, where it asked or was refused (ADR-071).
        let counts = deciding.asked || decided.decision == Decided::Reject;
        let kind = counts.then(|| word(&deciding.kind.unwrap_or(TallyKind::Other)));
        let scope = answer.scope.map(|scope| word(&scope));
        let rules = deciding.cited.map(|cited| json(&cited.rules));
        writing.insert(&set!("decisions";
            "id" => id.clone(),
            "project_id" => context.project_id.clone(),
            "permission_request_id" => asked.request_id.clone(),
            "outcome" => outcome(decided.decision).to_owned(),
            "scope" => scope.clone().unwrap_or_else(|| "once".to_owned()),
            "agent_option_id" => or_null(answer.option_id.clone()),
            "reason" => or_null(decided.reason.clone()),
            "decided_by_actor_id" => deciding.actor_id.to_owned(),
            "rule" => or_null(rules.as_ref().map(Json::text)),
            "policy_id" => or_null(deciding.cited.map(|cited| cited.policy_id.clone())),
            "action_digest" => asked.digest.clone(),
            "kind" => or_null(kind.clone()),
            "sender_kind" => deciding.from.sender_kind.to_owned(),
            "sender_device_id" => or_null(deciding.from.sender_device_id.clone()),
            "decided_at" => writing.timestamp()?,
        ))?;
        writing.record(&Fact {
            project_id: Some(&context.project_id),
            aggregate_type: AggregateType::Decision,
            aggregate_id: &id,
            revision: 1,
            kind: "decision.made",
            payload: fields! {
                "outcome" => outcome(decided.decision),
                "optionId" => answer.option_id,
                "scope" => scope,
                "reason" if decided.reason.as_deref(),
                "rules" if rules,
                "saved" if deciding.saved.map(json),
                "kind" if kind,
            },
            actor_id: deciding.actor_id,
            command_id: deciding.command_id,
        })?;
        move_request(
            writing,
            &context.project_id,
            &asked.request_id,
            ("decided", "permission_request.decided"),
            None,
            deciding.actor_id,
        )?;
        if let (Some(lines), Some(guard)) = (deciding.pass, self.guard()) {
            let session_id = context.session_id.clone();
            writing.once_kept(move || {
                // A pass that can't be written leaves the guard as it is: the command says what stopped it.
                if let Err(error) = guard.let_past(&session_id, &lines) {
                    tracing::warn!(error = %error, "Could not let past git's guard what the person allowed");
                }
            });
        }
        Ok(())
    }
}

/// What the writes of the person's command are caused by.
pub(crate) fn cause_of(envelope: &Envelope) -> Cause {
    Cause {
        actor_id: envelope.actor_id.clone(),
        command_id: Some(envelope.command_id.clone()),
    }
}
