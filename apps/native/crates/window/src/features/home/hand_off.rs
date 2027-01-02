//! A chat with no project made a task: what its project's coordinator is told, its title and every message the person
//! sent in it, read from its thread page by page, however long it is and whether the window had read it or not.

use althar_client::{Calls, Failed};
use althar_contract::{GetThreadPayload, ThreadItem, calls};
use althar_words::words;

use crate::shared::composer::history::as_quote;

/// How many items a page of the thread read for it holds: the most a read takes.
const PAGE: i64 = 500;

/// What the coordinator is told, making a task of a chat: its title, and what the person said in it, quoted.
pub fn task_of_chat(title: &str, said: &[String]) -> String {
    std::iter::once(words().app.projects.hand_off.ask(title))
        .chain(said.iter().map(|said| as_quote(said)))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// What the person said among a thread's items, in order.
pub fn said_among(items: &[ThreadItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::UserMessageItem(message) if !message.content.text.trim().is_empty() => {
                Some(message.content.text.clone())
            }
            _ => None,
        })
        .collect()
}

/// What the person said in a chat's thread, every page of it, oldest first.
pub async fn said_in_chat(calls: &Calls, thread_id: &str) -> Result<Vec<String>, Failed> {
    let read = |before: Option<i64>| {
        calls.call::<calls::GetThread>(GetThreadPayload {
            thread_id: thread_id.to_owned(),
            before,
            limit: Some(PAGE),
            ..Default::default()
        })
    };
    let mut page = read(None).await?;
    let mut said = said_among(&page.items);
    while page.earlier {
        let Some(first) = page.items.first().and_then(sequence_of) else {
            break;
        };
        page = read(Some(first)).await?;
        let mut earlier = said_among(&page.items);
        earlier.append(&mut said);
        said = earlier;
    }
    Ok(said)
}

/// Where an item is in its thread.
fn sequence_of(item: &ThreadItem) -> Option<i64> {
    serde_json::to_value(item)
        .ok()?
        .get("sequence")?
        .as_f64()
        .map(|sequence| sequence as i64)
}
