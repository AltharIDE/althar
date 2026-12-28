//! An item as a window reads it, a task's card among them (`shown`, `cardOfAtOnce`, packages/runtime/src/read/queries/
//! {items,cards}.ts).

use althar_rt_store::{Instance, ReadError};
use althar_wire::generated::ThreadItem;
use rusqlite::Connection;
use serde_json::json;

use super::{ItemRow, Where, item_of, item_rows};
use crate::cards::Cards;
use crate::json::{parse, text};
use crate::nulls::SaysNulls;

/// An item of a page: its own content, or, a task's card, the task's; none where the thread keeps it for Althar, or the
/// task has no card.
pub fn shown(cards: &Cards<'_>, row: &ItemRow) -> Result<Option<ThreadItem>, ReadError> {
    if row.kind != "task" {
        return item_of(row);
    }
    let task_id = parse(&row.content);
    let Some(card) = cards.of_task(text(&task_id, "taskId"))? else {
        return Ok(None);
    };
    let item = json!({
        "id": row.id,
        "sequence": row.sequence,
        "agentId": null,
        "createdAt": row.created_at,
        "kind": "task",
        "content": card,
    });
    let mut item: ThreadItem = serde_json::from_value(item)
        .map_err(|error| ReadError::unreadable(format!("the task {}", row.id), error))?;
    if let ThreadItem::TaskItem(item) = &mut item {
        item.content.say_nulls(&card);
    }
    Ok(Some(item))
}

/// One item, read by id: none for one the thread keeps for Althar and never shows, which is there, only not for the
/// window; not found, one that isn't.
pub fn item_shown(
    connection: &Connection,
    instance: &Instance,
    cards: &Cards<'_>,
    thread_id: &str,
    item_id: &str,
) -> Result<Option<ThreadItem>, ReadError> {
    let which = Where {
        item_id: Some(item_id),
        limit: 1,
        ..Where::default()
    };
    let (items, _) = item_rows(connection, instance, thread_id, &which)?;
    match items.first() {
        Some(row) => shown(cards, row),
        None => Err(ReadError::not_found("thread item", item_id)),
    }
}
