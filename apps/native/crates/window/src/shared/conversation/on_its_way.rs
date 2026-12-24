//! A message on its way, as its press shows it at once: an item of the store's own, until the workspace's own message of
//! the same words is here.

use std::sync::Arc;

use althar_contract::{AttachedFile, Picture};
use althar_store::store::{Edit, Made};
use althar_store::wire::{KeptObject, ObjectKind};
use serde_json::json;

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
