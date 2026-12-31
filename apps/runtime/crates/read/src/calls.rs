//! A call that waits on the person, as every screen shows it (packages/runtime/src/read/queries/calls.ts): a permission,
//! an agent's question, a step that needs them, or what Althar asks before a Local task takes a checkout; and the calls
//! that wait, in a project or in every one.

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_rules::questions::{background_of, headline_of};
use althar_rules::shell::short_command;
use althar_rules::tools::plain_title;
use althar_wire::generated::{
    AttentionRequestAlways, AttentionRequestKind, AttentionRequestQuestion,
    AttentionRequestQuestionAskedBy, BoardCall, BoardCallReached, CheckoutAsk, HomeCall,
    HomeCallReached, HomeEventStepResultStep, Irreversible, QuestionField, StuckStep,
    StuckStepCause, StuckStepTriedItem, StuckStepWhy,
};
use rusqlite::Connection;
use serde_json::Value;

use crate::json::{decoded, is_true, parse, text, text_or_none, text_or_null};

/// A call that waits, as the store has it (`callRows`).
#[derive(Clone, Debug, Default)]
pub struct CallRow {
    pub id: String,
    pub kind: String,
    pub payload: String,
    pub created_at: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub thread_id: String,
    pub task_title: Option<String>,
    pub task_slug: Option<String>,
    pub project_name: String,
    /// For a question: the agent and model of the session that asked.
    pub asker_agent_id: Option<String>,
    pub asker_model: Option<String>,
}

/// A task's calls, and the questions a project's coordinator asks in its conversation, of the projects `where` finds.
macro_rules! waiting_calls {
    ($where:literal) => {
        concat!(
            "SELECT id, kind, payload, created_at, project_id, task_id, thread_id, task_title, task_slug, project_name,
        (SELECT agent_id FROM provider_sessions WHERE id = asker) AS asker_agent_id,
        (SELECT model FROM provider_sessions WHERE id = asker) AS asker_model
      FROM (
        SELECT a.id, a.kind, a.payload, a.created_at, a.project_id, k.id AS task_id, t.id AS thread_id, k.title AS task_title, k.slug AS task_slug,
          p.name AS project_name, a.provider_session_id AS asker
        FROM attention_requests a JOIN tasks k ON k.id = a.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        JOIN projects p ON p.id = a.project_id
        WHERE ", $where, " AND a.state = 'open'
        UNION ALL
        SELECT a.id, a.kind, a.payload, a.created_at, a.project_id, NULL, t.id, NULL, NULL, p.name, a.provider_session_id
        FROM attention_requests a JOIN threads t ON t.id = a.thread_id AND t.kind = 'coordinator'
        JOIN projects p ON p.id = a.project_id
        WHERE ", $where, " AND a.state = 'open' AND a.task_id IS NULL AND a.kind = 'question')
      ORDER BY created_at, id"
        )
    };
}

/// The calls that wait on the person, in a project or, with none, in every one not archived, oldest first.
pub fn call_rows(
    connection: &Connection,
    project_id: Option<&str>,
) -> Result<Vec<CallRow>, ReadError> {
    let read = |row: &rusqlite::Row<'_>| {
        Ok(CallRow {
            id: row.get(0)?,
            kind: row.get(1)?,
            payload: row.get(2)?,
            created_at: row.get(3)?,
            project_id: row.get(4)?,
            task_id: row.get(5)?,
            thread_id: row.get(6)?,
            task_title: row.get(7)?,
            task_slug: row.get(8)?,
            project_name: row.get(9)?,
            asker_agent_id: row.get(10)?,
            asker_model: row.get(11)?,
        })
    };
    match project_id {
        None => rows(
            connection,
            waiting_calls!("p.archived_at IS NULL"),
            [],
            read,
        ),
        Some(id) => rows(connection, waiting_calls!("a.project_id = ?1"), [id], read),
    }
}

/// An agent's question as its call keeps it: what it asks, and its fields where they read.
pub fn question_of(payload: &Value) -> (String, Vec<QuestionField>) {
    let fields = payload.get("fields").and_then(Value::as_array);
    let read: Option<Vec<QuestionField>> =
        fields.and_then(|fields| fields.iter().map(|field| decoded(Some(field))).collect());
    (
        text(payload, "message").to_owned(),
        read.unwrap_or_default(),
    )
}

/// An agent's question as a call shows it: what it asks, why, and who asks.
fn asked_of(payload: &Value, call: &CallRow) -> AttentionRequestQuestion {
    let (message, fields) = question_of(payload);
    // What the agent said before, else what its question says past its headline.
    let why = match text(payload, "why") {
        "" => background_of(fields.first().map_or(&message, |field| &field.question)),
        why => why.to_owned(),
    };
    AttentionRequestQuestion {
        message,
        fields,
        why: Some(why).filter(|why| !why.is_empty()),
        asked_by: call
            .asker_agent_id
            .clone()
            .map(|agent_id| AttentionRequestQuestionAskedBy {
                agent_id,
                model: call.asker_model.clone(),
                ..Default::default()
            }),
        ..Default::default()
    }
}

/// A step that needs the person, as its call's payload holds it.
pub fn stuck_of(payload: &Value) -> StuckStep {
    let known = |key| text_or_none(payload, key).map(ToOwned::to_owned);
    let number = |key: &str| payload.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let why = payload.get("why");
    let tried = payload.get("tried").and_then(Value::as_array).map(|tried| {
        let read = tried
            .iter()
            .filter_map(|one| serde_json::from_value(one.clone()).ok());
        // Not one handed on, which this reading leaves out.
        read.filter(|one| *one != StuckStepTriedItem::HandedOn)
            .collect()
    });
    StuckStep {
        step: match text(payload, "step") {
            "review" => HomeEventStepResultStep::Review,
            "settle" => HomeEventStepResultStep::Settle,
            "publish" => HomeEventStepResultStep::Publish,
            _ => HomeEventStepResultStep::Implement,
        },
        why: why
            .and_then(|why| serde_json::from_value(why.clone()).ok())
            .unwrap_or(StuckStepWhy::FailedToStart),
        detail: known("detail"),
        agent_id: known("agentId"),
        round: number("round").into(),
        open: number("open").into(),
        tried,
        limit: decoded(payload.get("limit")),
        service: known("service"),
        model: known("model"),
        provider: known("provider"),
        cause: (text(payload, "why") == "local_cause").then(|| {
            let kept = payload.get("cause").unwrap_or(&Value::Null);
            let kept = |key| text_or_none(kept, key).map(ToOwned::to_owned);
            StuckStepCause {
                path: kept("path"),
                asked_at: kept("askedAt"),
                extra: Default::default(),
            }
        }),
        into: known("into"),
        queued: is_true(payload, "queued").then_some(true),
        effort: None,
        extra: Default::default(),
    }
}

/// What a checkout's ask says at a glance, as a card's headline: on another branch, or with changes not committed
/// (ADR-091).
fn checkout_title(payload: &Value) -> String {
    let repository = text_or_null(payload, "repository").unwrap_or_else(|| "Local".to_owned());
    if text(payload, "holdup") == "branch" {
        return format!("{repository} is on another branch");
    }
    // A step of git's under way says so: nothing it tracks may have changed, and there is nothing to commit (DEV-322).
    match text(payload, "midway") {
        "" => format!("{repository} has uncommitted changes"),
        midway => format!("{repository} is in the middle of a {midway}"),
    }
}

/// A call that waits on the person (`callOf`): what was asked, why it waits, and, for a step that needs them, which and
/// why. A board's or the home's call says it with its task ([`board_call`], [`home_call`]).
pub struct Call {
    pub kind: AttentionRequestKind,
    pub title: String,
    pub reason: String,
    pub command: Option<String>,
    /// The command as it reads at a glance.
    pub label: Option<String>,
    /// A permission the rules keep for the person whatever they let through: no "always allow" can answer it.
    pub held: Option<bool>,
    /// What a permission that can't be undone says on its card (ADR-097).
    pub irreversible: Option<Irreversible>,
    /// Where it reached the person besides the window: the device, and when.
    pub reached: Option<(String, String)>,
    /// Its lead was set aside to go on (ADR-097).
    pub set_aside: Option<bool>,
    pub stuck: Option<StuckStep>,
    pub checkout: Option<CheckoutAsk>,
    pub question: Option<AttentionRequestQuestion>,
    /// What an "always" would keep, for a permission that says (ADR-018); earlier ones don't.
    pub always: Option<AttentionRequestAlways>,
}

/// `callOf`.
pub fn call_of(call: &CallRow) -> Call {
    let payload = parse(&call.payload);
    let kind = match call.kind.as_str() {
        "stuck" => AttentionRequestKind::Stuck,
        "question" => AttentionRequestKind::Question,
        "checkout" => AttentionRequestKind::Checkout,
        _ => AttentionRequestKind::Permission,
    };
    let permission = call.kind == "permission";
    let question = (kind == AttentionRequestKind::Question).then(|| asked_of(&payload, call));
    let title = match (&question, kind) {
        (Some(asked), _) => headline_of(
            asked
                .fields
                .first()
                .map_or(&asked.message, |field| &field.question),
        ),
        (None, AttentionRequestKind::Checkout) => checkout_title(&payload),
        (None, _) => plain_title(text(&payload, "title")),
    };
    let command = text_or_null(&payload, "command");
    let reached = payload.get("reached").unwrap_or(&Value::Null);
    let (device, at) = (text(reached, "device"), text(reached, "at"));
    let checkout = (kind == AttentionRequestKind::Checkout)
        .then(|| decoded::<CheckoutAsk>(Some(&payload)))
        .flatten()
        // Read from the whole of what the call keeps, of which this is its own part.
        .map(|ask| CheckoutAsk {
            extra: Default::default(),
            ..ask
        });
    Call {
        kind,
        title,
        reason: text(&payload, "reason").to_owned(),
        label: command.as_deref().map(short_command),
        command,
        held: (permission && is_true(&payload, "held")).then_some(true),
        irreversible: decoded(payload.get("irreversible").filter(|_| permission)),
        reached: (!device.is_empty() && !at.is_empty()).then(|| (device.to_owned(), at.to_owned())),
        set_aside: is_true(&payload, "setAside").then_some(true),
        stuck: (kind == AttentionRequestKind::Stuck).then(|| stuck_of(&payload)),
        checkout,
        question,
        always: decoded(payload.get("always")),
    }
}

/// A call as a project's board has it.
pub fn board_call(row: &CallRow) -> BoardCall {
    let call = call_of(row);
    BoardCall {
        id: row.id.clone(),
        kind: call.kind,
        title: call.title,
        reason: call.reason,
        command: call.command,
        label: call.label,
        held: call.held,
        irreversible: call.irreversible,
        reached: call.reached.map(|(device, at)| BoardCallReached {
            device,
            at,
            extra: Default::default(),
        }),
        set_aside: call.set_aside,
        stuck: call.stuck,
        checkout: call.checkout,
        question: call.question,
        always: call.always,
        created_at: row.created_at.clone(),
        task_id: row.task_id.clone(),
        thread_id: row.thread_id.clone(),
        task_title: row.task_title.clone(),
        task_slug: row.task_slug.clone(),
        extra: Default::default(),
    }
}

/// A call as the home has it: with its project.
pub fn home_call(row: &CallRow) -> HomeCall {
    let call = board_call(row);
    HomeCall {
        id: call.id,
        kind: call.kind,
        title: call.title,
        reason: call.reason,
        command: call.command,
        label: call.label,
        held: call.held,
        irreversible: call.irreversible,
        reached: call.reached.map(|reached| HomeCallReached {
            device: reached.device,
            at: reached.at,
            extra: reached.extra,
        }),
        set_aside: call.set_aside,
        stuck: call.stuck,
        checkout: call.checkout,
        question: call.question,
        always: call.always,
        created_at: call.created_at,
        project_id: row.project_id.clone(),
        task_id: call.task_id,
        thread_id: call.thread_id,
        task_title: call.task_title,
        task_slug: call.task_slug,
        extra: call.extra,
    }
}
