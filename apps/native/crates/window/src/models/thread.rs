//! A task's conversation, as a placeholder shows it (the renderer's `features/task` and `shared/conversation`): its
//! thread's items as text, the earlier pages read as the person scrolls back to the top, and a composer whose message
//! shows at once as on its way, then as the workspace's own once it arrives.

use std::collections::HashMap;
use std::sync::Arc;

use althar_client::Press;
use althar_contract::calls;
use althar_contract::{AttachedFile, Disposition, Picture, SendPayload};
use althar_store::screens::Thread;
use althar_store::store::{Edit, Made, Shown, ShownById};
use althar_store::wire::{KeptObject, ObjectKind};
use indexmap::IndexSet;
use serde_json::{Value, json};

use super::items::{ItemRow, row_of};

/// A row as the conversation's list holds it: made once for each item, and the same while its item is.
pub type Row = Arc<ItemRow>;

/// What a task's conversation shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ThreadView {
    /// The task's title, from its card, where the store holds it.
    pub title: Option<String>,
    pub rows: Arc<Vec<Row>>,
    /// The sequence of the last item held, which a message on its way is shown after.
    pub last_sequence: f64,
    /// Its items are read, or failed, or the workspace has no such thread: it draws as itself.
    pub ready: bool,
    /// All of it is held: nothing earlier to read.
    pub whole: bool,
    pub missing: bool,
}

/// The task whose thread this is, by its card's id: found among the cards the store holds.
pub fn task_of_thread(thread_id: &str, cards: &ShownById) -> Option<String> {
    cards.values().find_map(|card| {
        let task = card.task()?;
        (task.get("threadId").and_then(Value::as_str) == Some(thread_id))
            .then(|| card.id().to_owned())
    })
}

/// The project a thread's task is in, where the store holds its card.
pub fn project_of_thread(
    thread_id: &str,
    snapshot: &althar_store::store::Snapshot,
) -> Option<String> {
    let card = task_of_thread(thread_id, &snapshot.cards)?;
    snapshot.cards.get(&card)?.project_id().map(str::to_owned)
}

/// A task's title, from its card.
pub fn title_of(card: &KeptObject) -> Option<String> {
    card.task()?
        .get("title")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// The rows of a thread's items, each made once: made again only where its item, or whether it is on its way, changed.
#[derive(Default)]
pub struct Rows {
    made: HashMap<String, (Shown, bool, Row)>,
}

impl Rows {
    /// The rows of these items, `pressed` the commands of the presses held: a message on its way has its command's id.
    pub fn of(&mut self, items: &[Shown], pressed: &IndexSet<String>) -> Vec<Row> {
        let mut made = HashMap::with_capacity(items.len());
        let rows = items
            .iter()
            .filter_map(|item| {
                let pending = pressed.contains(item.id());
                let row = match self.made.remove(item.id()) {
                    Some((was, was_pending, row))
                        if Arc::ptr_eq(&was, item) && was_pending == pending =>
                    {
                        row
                    }
                    _ => Arc::new(row_of(item, pressed)?),
                };
                made.insert(item.id().to_owned(), (item.clone(), pending, row.clone()));
                Some(row)
            })
            .collect();
        self.made = made;
        rows
    }
}

/// What the conversation shows, of its thread, its task's title and the presses held.
pub fn thread_view(
    thread: &Thread,
    title: Option<String>,
    pressed: &IndexSet<String>,
    rows: &mut Rows,
) -> ThreadView {
    let last_sequence = thread
        .items
        .iter()
        .filter_map(|item| item.item()?.get("sequence")?.as_f64())
        .fold(0.0, f64::max);
    ThreadView {
        title,
        rows: Arc::new(rows.of(&thread.items, pressed)),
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

    /// Empties the field, as a message leaves it, and forgets why the last didn't go.
    pub fn clear(&mut self) {
        self.text.clear();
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
                message_on_its_way(
                    thread_id,
                    command_id,
                    &body,
                    after + 1.0,
                    &OnItsWay::default(),
                )
                .into_iter()
                .collect()
            },
        );
        Some((press, body))
    }

    /// The message didn't go, or may not have: its words are back in the field, after what was written since, with
    /// why (the renderer's `withQueued`, as its composer gives a message back on any failure).
    pub fn given_back(&mut self, body: &str, why: &str) {
        self.text = if self.text.trim().is_empty() {
            body.to_owned()
        } else {
            format!("{}\n\n{body}", self.text.trim_end())
        };
        self.failed = Some(why.to_owned());
    }
}

/// How a message on its way stands, as its press shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnItsWay {
    /// It waits its turn, in the composer's queue.
    pub queued: bool,
    /// It stops what the agent is doing, to be read first.
    pub interrupting: bool,
    /// When it was sent, as the wire says a time.
    pub at: String,
    /// The images and files that go with it.
    pub pictures: Vec<Picture>,
    pub files: Vec<AttachedFile>,
}

/// A message on its way, as its press shows it: an item of its own, by its command's id, after the last item, until
/// the workspace's own message of the same words is here.
pub fn message_on_its_way(
    thread_id: &str,
    command_id: &str,
    body: &str,
    sequence: f64,
    sent: &OnItsWay,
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
            "createdAt": sent.at,
            "content": { "text": body, "links": [], "pictures": sent.pictures, "files": sent.files },
            "input": {
                "state": if sent.queued { "queued" } else { "delivered" },
                "interrupting": sent.interrupting,
            },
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
