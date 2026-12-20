//! A task's conversation, as a placeholder shows it (the renderer's `features/task` and `shared/conversation`): its
//! thread's items as text, the earlier pages read as the person scrolls back to the top, and a composer whose message
//! shows at once as on its way, then as the workspace's own once it arrives.

use std::sync::Arc;

use althar_contract::calls;
use althar_contract::{Disposition, SendPayload};
use althar_store::screens::Thread;
use althar_store::store::{Edit, Made, Snapshot};
use althar_store::wire::{KeptObject, ObjectKind};
use indexmap::IndexSet;
use serde_json::{Value, json};

use super::items::{ItemRow, row_of};
use crate::press::Press;

/// What a task's conversation shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ThreadView {
    /// The task's title, from its card, where the store holds it.
    pub title: Option<String>,
    pub rows: Vec<ItemRow>,
    /// The sequence of the last item held, which a message on its way is shown after.
    pub last_sequence: f64,
    /// Its items are read, or failed, or the workspace has no such thread: it draws as itself.
    pub ready: bool,
    /// All of it is held: nothing earlier to read.
    pub whole: bool,
    pub missing: bool,
}

/// The task's title: the card whose task's thread this is.
pub fn title_of(thread_id: &str, snapshot: &Snapshot) -> Option<String> {
    snapshot.cards.values().find_map(|card| {
        let task = card.task()?;
        (task.get("threadId").and_then(Value::as_str) == Some(thread_id))
            .then(|| task.get("title").and_then(Value::as_str).map(str::to_owned))
            .flatten()
    })
}

pub fn thread_view(
    thread_id: &str,
    thread: &Thread,
    snapshot: &Snapshot,
    pressed: &IndexSet<String>,
) -> ThreadView {
    let last_sequence = thread
        .items
        .iter()
        .filter_map(|item| item.item()?.get("sequence")?.as_f64())
        .fold(0.0, f64::max);
    ThreadView {
        title: title_of(thread_id, snapshot),
        rows: thread
            .items
            .iter()
            .filter_map(|item| row_of(item, pressed))
            .collect(),
        last_sequence,
        ready: thread.held.read || thread.held.failed || thread.held.missing,
        whole: thread.held.whole,
        missing: thread.held.missing,
    }
}

/// Reading the thread's earlier pages as the person scrolls back to its top: one at a time, and none while one fails
/// until the person scrolls back again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Earlier {
    reading: bool,
    failed: Option<String>,
}

impl Earlier {
    /// Whether to read the next earlier page: the top is on show, there is more, and none is being read.
    pub fn wants(&self, at_top: bool, whole: bool) -> bool {
        at_top && !whole && !self.reading
    }

    pub fn begin(&mut self) {
        self.reading = true;
        self.failed = None;
    }

    /// The page is read, or failed with why.
    pub fn end(&mut self, failed: Option<String>) {
        self.reading = false;
        self.failed = failed;
    }

    pub fn reading(&self) -> bool {
        self.reading
    }

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}

/// What the composer holds: what is written, and why the last message didn't go, where it didn't.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composer {
    text: String,
    failed: Option<String>,
}

impl Composer {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    pub fn insert(&mut self, text: &str) {
        self.text.push_str(text);
        self.failed = None;
    }

    pub fn backspace(&mut self) {
        self.text.pop();
    }

    /// What is written, sent to the task's lead: a press that shows it at once, after the last item, as a message on
    /// its way, and the words it sends. The field empties as it is pressed; none while nothing is written.
    pub fn send(&mut self, thread_id: &str, after: f64) -> Option<(Press<calls::Send>, String)> {
        let body = self.text.trim().to_owned();
        if body.is_empty() {
            return None;
        }
        self.text.clear();
        self.failed = None;
        let press = Press::<calls::Send>::new(
            |command_id| SendPayload {
                body: body.clone(),
                command_id: command_id.to_owned(),
                disposition: Disposition::InterruptAndContinue,
                thread_id: thread_id.to_owned(),
                canvas_comments: None,
                comments: None,
                dictated: None,
                files: None,
                images: None,
                extra: Default::default(),
            },
            |command_id| {
                message_on_its_way(thread_id, command_id, &body, after + 1.0)
                    .into_iter()
                    .collect()
            },
        );
        Some((press, body))
    }

    /// The message may not have gone: it stays on its way until the workspace's own is here or its time is out, and the
    /// composer says why.
    pub fn lost(&mut self, why: &str) {
        self.failed = Some(why.to_owned());
    }

    /// The workspace refused the message: its words are back in the field, before what was written since, with why.
    pub fn refused(&mut self, body: &str, why: &str) {
        self.text = if self.text.is_empty() {
            body.to_owned()
        } else {
            format!("{body}\n{}", self.text)
        };
        self.failed = Some(why.to_owned());
    }
}

/// A message on its way, as its press shows it: an item of its own, by its command's id, after the last item, until
/// the workspace's own message of the same words is here.
pub fn message_on_its_way(
    thread_id: &str,
    command_id: &str,
    body: &str,
    sequence: f64,
) -> Option<Edit> {
    let made = KeptObject::from_json(json!({
        "kind": "item",
        "id": command_id,
        "threadId": thread_id,
        "at": 0,
        "item": {
            "id": command_id,
            "kind": "user_message",
            "sequence": sequence,
            "agentId": null,
            "createdAt": "",
            "content": { "text": body, "links": [], "pictures": [], "files": [] },
            "input": null,
        },
    }))
    .ok()
    .map(Arc::new)?;
    let words = body.to_owned();
    Some(
        Edit::new(ObjectKind::Item, command_id, move |_| Some(made.clone())).made(Made::As(
            Arc::new(move |object: &KeptObject| words_of(object) == Some(words.as_str())),
        )),
    )
}

/// A message's words, as the person sent them; none for any other item.
fn words_of(object: &KeptObject) -> Option<&str> {
    let item = object.item()?;
    if item.get("kind")?.as_str()? != "user_message" {
        return None;
    }
    item.get("content")?.get("text")?.as_str().map(str::trim)
}
