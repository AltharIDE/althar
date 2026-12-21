//! Thread items of each kind, as the runtime gives them (the renderer's `tests/fixtures.ts`' `items`), built from the
//! wire's JSON so a test says what it means in the fields the wire has.
#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, Ordering};

use althar_contract::ThreadItem;
use serde_json::{Map, Value, json};

pub const NOW: &str = "2026-05-12T09:00:00.000Z";

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn next() -> (String, u64) {
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    (format!("i{sequence}"), sequence)
}

/// `base` with what `over` says laid over it, object by object.
pub fn merged(base: Value, over: Value) -> Value {
    match (base, over) {
        (Value::Object(mut base), Value::Object(over)) => {
            for (key, value) in over {
                let was = base.remove(&key).unwrap_or(Value::Null);
                base.insert(
                    key,
                    if was.is_object() && value.is_object() {
                        merged(was, value)
                    } else {
                        value
                    },
                );
            }
            Value::Object(base)
        }
        (_, over) => over,
    }
}

fn item(value: Value) -> ThreadItem {
    serde_json::from_value(value).expect("an item the wire has")
}

/// A thread item from its JSON.
pub fn from_json(value: Value) -> ThreadItem {
    item(value)
}

fn base(kind: &str, agent: Option<&str>, content: Value) -> Value {
    let (id, sequence) = next();
    json!({ "id": id, "sequence": sequence, "createdAt": NOW, "agentId": agent, "kind": kind, "content": content })
}

/// The same item with fields laid over it (`{ ...item, id: 'i5', sequence: 5 }`).
pub fn with(item_: &ThreadItem, over: Value) -> ThreadItem {
    item(merged(serde_json::to_value(item_).unwrap(), over))
}

pub fn you(text: &str) -> ThreadItem {
    you_with(text, json!({ "state": "delivered", "interrupting": false }))
}

pub fn you_with(text: &str, input: Value) -> ThreadItem {
    let mut value = base(
        "user_message",
        None,
        json!({ "text": text, "links": [], "pictures": [], "files": [] }),
    );
    value["input"] = input;
    item(value)
}

pub fn says(text: &str) -> ThreadItem {
    item(base(
        "agent_message",
        Some("claude-code"),
        json!({ "text": text, "pictures": [], "files": [] }),
    ))
}

pub fn thinks(text: &str) -> ThreadItem {
    item(base(
        "agent_thought",
        Some("claude-code"),
        json!({ "text": text, "pictures": [], "files": [] }),
    ))
}

/// A message that hands back pictures or files beside its words.
pub fn hands(text: &str, handed: Value) -> ThreadItem {
    item(base(
        "agent_message",
        Some("claude-code"),
        merged(json!({ "text": text, "pictures": [], "files": [] }), handed),
    ))
}

pub fn tool(content: Value) -> ThreadItem {
    item(base(
        "tool_call",
        Some("claude-code"),
        merged(
            json!({
                "title": "Read checkout.ts", "toolKind": "read", "status": "completed", "command": null,
                "locations": [], "declined": false, "pictures": [], "files": [], "output": null, "exit": null,
            }),
            content,
        ),
    ))
}

/// A file mention, as the wire has it.
pub fn mention(path: &str, how: &str, bytes: Option<f64>) -> Value {
    json!({ "path": path, "how": how, "mediaType": null, "bytes": bytes, "title": null })
}

/// A picture, as the wire has it.
pub fn picture(over: Value) -> Value {
    merged(
        json!({ "digest": "a".repeat(64), "mediaType": "image/png", "bytes": 212 * 1024, "width": 1440, "height": 900, "name": null, "unkept": null }),
        over,
    )
}

pub fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}
