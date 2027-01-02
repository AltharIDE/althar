//! What screens are made of, as objects (packages/runtime/src/read/queries/objects.ts): a task's card with the calls it
//! waits on, a thread's item, a project; and the items a change moved, found through the records they show.

use std::collections::HashMap;

use althar_kit::clock::iso_of_millis;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{
    BoardTask, CardObject, CardObjectHere, CardObjectHereLocalTaken, CheckoutWait, FeedObject,
    GoneObject, GoneObjectOf, HeardBoardCall, Holder,
};
use rusqlite::Connection;
use serde_json::Value;

use crate::calls::{CallRow, board_call};
use crate::cards::on_home;
use crate::json::{parse, text_or_none};

/// What moves items that stand for its record wherever they are: a card in the coordinator's thread, a call, a draft.
pub const BY_RECORD: [&str; 5] = [
    "card",
    "decision",
    "attention_request",
    "issue_draft",
    "review_draft",
];

pub fn gone(of: GoneObjectOf, id: &str, at: i64) -> FeedObject {
    FeedObject::GoneObject(GoneObject {
        at,
        id: id.to_owned(),
        of,
        kind: Default::default(),
        extra: Default::default(),
    })
}

/// The calls that wait on a task, or, of none, on its project's coordinator.
pub fn waiting(calls: &[CallRow], task_id: Option<&str>) -> Vec<HeardBoardCall> {
    let its = calls
        .iter()
        .filter(|call| call.task_id.as_deref() == task_id);
    its.map(|call| HeardBoardCall::BoardCall(board_call(call)))
        .collect()
}

/// A task's card as an object (`cardObject`): its board's card and the calls it waits on, where it shows, and, apart, what
/// is so only on this computer (who works Local here). Another task it names as it waits for a place or a checkout is
/// named by id alone, as the card of a project a client may not see would otherwise say what it is. Gone where the task
/// has no card and waits on no call. When the clock alone moves it next is said where it can be told (`turnsAt`).
pub fn task_card(
    device_id: &str,
    project_id: &str,
    task_id: &str,
    at: i64,
    calls: &[CallRow],
    (mut task, turns_at): (Option<BoardTask>, Option<i64>),
) -> FeedObject {
    let calls = waiting(calls, Some(task_id));
    if task.is_none() && calls.is_empty() {
        return gone(GoneObjectOf::Card, task_id, at);
    }
    let here = task.as_mut().and_then(|task| {
        let plan = task.plan.as_mut()?;
        // Nobody working Local is said too: a null its plan keeps beside what its type knows (`nulls`).
        let nobody = plan.extra.remove("localTaken").is_some();
        let taken = plan.local_taken.take();
        (nobody || taken.is_some()).then(|| CardObjectHere {
            device_id: device_id.to_owned(),
            local_taken: taken.map(|taken| CardObjectHereLocalTaken {
                task_id: taken.task_id,
                ..Default::default()
            }),
            ..Default::default()
        })
    });
    if let Some(task) = task.as_mut() {
        let holders = task
            .queued
            .as_mut()
            .and_then(|queued| queued.holders.as_mut());
        for holder in holders.into_iter().flatten() {
            if holder.task_id != task_id {
                *holder = Holder {
                    task_id: std::mem::take(&mut holder.task_id),
                    kept: holder.kept,
                    title: String::new(),
                    thread_id: None,
                    running: Vec::new(),
                    agent_id: None,
                    reason: None,
                    role: None,
                    extra: Default::default(),
                };
            }
        }
        if let Some(CheckoutWait::Taken(taken)) = task.waits_for_checkout.as_mut() {
            taken.by.title = String::new();
        }
    }
    FeedObject::CardObject(CardObject {
        at,
        calls,
        here,
        id: task_id.to_owned(),
        kind: Default::default(),
        on_home: task.as_ref().is_some_and(on_home),
        project_id: project_id.to_owned(),
        settled: task
            .as_ref()
            .is_some_and(|task| task.phase == althar_wire::generated::TaskPhase::Settled),
        task,
        turns_at: turns_at.map(iso_of_millis),
        extra: Default::default(),
    })
}

/// A project's own card: the calls of no task, which wait in its coordinator's conversation.
pub fn own_card(project_id: &str, at: i64, calls: &[CallRow]) -> FeedObject {
    FeedObject::CardObject(CardObject {
        at,
        calls: waiting(calls, None),
        here: None,
        id: project_id.to_owned(),
        kind: Default::default(),
        on_home: false,
        project_id: project_id.to_owned(),
        settled: false,
        task: None,
        turns_at: None,
        extra: Default::default(),
    })
}

/// A change that may move items, by what it is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Moving {
    pub aggregate_type: String,
    pub aggregate_id: String,
    /// The thread it is in, where it is found by its thread.
    pub thread_id: Option<String>,
}

/// An item, by id, and the thread it is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub id: String,
    pub thread_id: String,
}

/// The items a change moved; none known (`unknown`) where it moves items that can't be found cheaply.
pub type Found = Option<Vec<Moved>>;

fn moved(row: &rusqlite::Row<'_>) -> rusqlite::Result<Moved> {
    Ok(Moved {
        id: row.get(0)?,
        thread_id: row.get(1)?,
    })
}

/// The items each of a batch's changes moved through the records they show, in order (`itemsMoved`). An item changed
/// moves itself, and as a question, the tool call it asks for, which it stands in place of; a notice that a thread's
/// start failed moves whether each message waiting there is read, which isn't found cheaply.
pub fn items_moved(connection: &Connection, changes: &[Moving]) -> Result<Vec<Found>, ReadError> {
    let ids: Vec<&str> = changes
        .iter()
        .filter(|change| change.aggregate_type == "thread_item")
        .map(|change| change.aggregate_id.as_str())
        .collect();
    let mut items_of: HashMap<String, Found> = HashMap::new();
    if !ids.is_empty() {
        let found: Vec<(Moved, String, Option<String>, String)> = rows(
            connection,
            // The ids as one JSON list, where the TypeScript writes each as a parameter.
            "SELECT id, thread_id, kind, provider_session_id, content FROM thread_items
        WHERE id IN (SELECT value FROM json_each(?1)) AND kind IN ('question', 'notice')",
            [Value::from(ids).to_string()],
            |row| Ok((moved(row)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )?;
        for (item, kind, session_id, content) in found {
            let content = parse(&content);
            if kind == "notice" {
                let failed = content.get("startFailed").is_some_and(Value::is_object);
                if failed || text_or_none(&content, "waitsForWorker").is_some() {
                    items_of.insert(item.id, None);
                }
                continue;
            }
            // Its tool call shows whether it asks, by the call's own columns.
            let call = match (text_or_none(&content, "toolCallId"), session_id) {
                (Some(call), Some(session)) => first(
                    connection,
                    "SELECT id, thread_id FROM thread_items
                WHERE provider_session_id = ?1 AND tool_call_id = ?2",
                    [&session, call],
                    moved,
                )?,
                _ => None,
            };
            items_of.insert(
                item.id.clone(),
                Some([item].into_iter().chain(call).collect()),
            );
        }
    }
    changes
        .iter()
        .map(|change| look_up(connection, change, &items_of))
        .collect()
}

/// The items a change moved through the records they show, found for it alone (`lookUp`).
fn look_up(
    connection: &Connection,
    change: &Moving,
    items_of: &HashMap<String, Found>,
) -> Result<Found, ReadError> {
    let id = change.aggregate_id.as_str();
    let thread = change.thread_id.as_deref();
    let by_subject = |kind: &str| {
        rows(
            connection,
            "SELECT id, thread_id FROM thread_items WHERE subject_id = ?1 AND kind = ?2",
            [id, kind],
            moved,
        )
    };
    let found = match change.aggregate_type.as_str() {
        "thread_item" => {
            if let Some(found) = items_of.get(id) {
                return Ok(found.clone());
            }
            vec![Moved {
                id: id.to_owned(),
                thread_id: thread.unwrap_or("").to_owned(),
            }]
        }
        // A session's model is what each item of its turns names, where the turn kept none, and its state says whether a
        // message waiting in its thread is read: more than is found cheaply.
        "provider_session" => return Ok(None),
        // A message delivered changes its input, not its item, and so does the turn that took it: what shows it moves.
        "user_input" => rows(
            connection,
            "SELECT id, thread_id FROM thread_items WHERE thread_id = ?1 AND user_input_id = ?2",
            (thread, id),
            moved,
        )?,
        "turn_delivery" => rows(
            connection,
            "SELECT i.id, i.thread_id FROM turn_delivery_inputs di JOIN thread_items i ON i.user_input_id = di.user_input_id
          WHERE di.delivery_id = ?1 AND i.thread_id = ?2",
            (id, thread),
            moved,
        )?,
        // A task's card in a coordinator's thread is its card.
        "card" => by_subject("task")?,
        "attention_request" => by_subject("question")?,
        kind @ ("issue_draft" | "review_draft") => by_subject(kind)?,
        // A call answered: the tool call whose permission it decides, or the question it answers.
        "decision" => rows(
            connection,
            "SELECT i.id, i.thread_id FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
            JOIN thread_items i ON i.provider_session_id = r.provider_session_id AND i.tool_call_id = r.tool_call_id
            WHERE d.id = ?1 AND i.kind = 'tool_call'
          UNION SELECT i.id, i.thread_id FROM decisions d JOIN thread_items i ON i.subject_id = d.attention_request_id
            WHERE d.id = ?1 AND i.kind = 'question'",
            [id],
            moved,
        )?,
        _ => Vec::new(),
    };
    Ok(Some(found))
}
