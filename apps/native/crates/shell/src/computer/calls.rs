//! What a task's lead asks of this computer, as the runtime sends it (`computerBridge.ts`), read again here whole: a
//! call that isn't one, or says more than it may, is refused; and what is answered.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Whose turn it is, taken by the runtime from the agent's session, never from what it asked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    pub task_id: String,
    pub session_id: String,
    pub thread_id: String,
    pub turn_id: String,
    pub title: String,
}

impl Owner {
    pub fn of(value: &Value) -> Option<Owner> {
        let owner: Owner = serde_json::from_value(value.clone()).ok()?;
        let named = is_task(&owner.task_id)
            && [&owner.session_id, &owner.thread_id, &owner.turn_id]
                .iter()
                .all(|id| words(id, 100))
            && words(&owner.title, 240);
        named.then_some(owner)
    }

    pub fn same_turn(&self, other: &Owner) -> bool {
        self.session_id == other.session_id && self.turn_id == other.turn_id
    }
}

pub fn is_task(id: &str) -> bool {
    id.strip_prefix("task_")
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(hex))
}

fn hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

/// Whether an app is named by the id Althar gave it, rather than by its name, bundle id or path.
pub fn is_id(text: &str) -> bool {
    text.len() == 36 && text.bytes().all(|byte| hex(byte) || byte == b'-')
}

fn words(text: &str, most: usize) -> bool {
    !text.is_empty() && text.encode_utf16().count() <= most && !text.contains('\0')
}

/// A place on the latest screenshot, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pixel {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Place {
    Element(Element),
    Point(Pixel),
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub element: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Call {
    Status {},
    Request {
        reason: String,
    },
    Launch {
        app: String,
    },
    Observe {
        target: String,
        #[serde(default)]
        screenshot: Option<bool>,
    },
    Evidence {
        target: String,
        caption: String,
    },
    Click {
        target: String,
        observation: String,
        #[serde(default)]
        foreground: Option<bool>,
        at: Place,
        #[serde(default)]
        button: Option<Button>,
        #[serde(default)]
        double: Option<bool>,
    },
    Type {
        target: String,
        observation: String,
        #[serde(default)]
        foreground: Option<bool>,
        text: String,
        #[serde(default)]
        at: Option<Place>,
    },
    Key {
        target: String,
        observation: String,
        #[serde(default)]
        foreground: Option<bool>,
        keys: Vec<String>,
    },
    Scroll {
        target: String,
        observation: String,
        #[serde(default)]
        foreground: Option<bool>,
        at: Pixel,
        direction: Direction,
    },
    Drag {
        target: String,
        observation: String,
        #[serde(default)]
        foreground: Option<bool>,
        from: Pixel,
        to: Pixel,
    },
    Release {},
}

/// The most a place on a screenshot may be.
const FURTHEST: u16 = 32_767;

fn is_target(target: &str) -> bool {
    target == "desktop" || is_id(target)
}

fn is_place(place: &Place) -> bool {
    match place {
        Place::Point(at) => is_pixel(at),
        Place::Element(Element { element }) => element.strip_prefix('e').is_some_and(|number| {
            (1..=4).contains(&number.len())
                && !number.starts_with('0')
                && number.bytes().all(|byte| byte.is_ascii_digit())
        }),
    }
}

fn is_pixel(at: &Pixel) -> bool {
    at.x <= FURTHEST && at.y <= FURTHEST
}

fn is_key(key: &str) -> bool {
    (1..=32).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_+.-".contains(&byte))
}

impl Call {
    pub fn of(value: &Value) -> Option<Call> {
        // An option given as null isn't one left out.
        if value.as_object()?.values().any(Value::is_null) {
            return None;
        }
        let call: Call = serde_json::from_value(value.clone()).ok()?;
        let holds = match &call {
            Call::Status {} | Call::Release {} => true,
            Call::Request { reason } => words(reason, 360),
            Call::Launch { app } => words(app, 240),
            Call::Observe { target, .. } => is_target(target),
            Call::Evidence { target, caption } => is_target(target) && words(caption, 240),
            Call::Click {
                target,
                observation,
                at,
                ..
            } => is_target(target) && is_id(observation) && is_place(at),
            Call::Type {
                target,
                observation,
                text,
                at,
                ..
            } => {
                is_target(target)
                    && is_id(observation)
                    && words(text, 12_000)
                    && at.as_ref().is_none_or(is_place)
            }
            Call::Key {
                target,
                observation,
                keys,
                ..
            } => {
                is_target(target)
                    && is_id(observation)
                    && (1..=5).contains(&keys.len())
                    && keys.iter().all(|key| is_key(key))
            }
            Call::Scroll {
                target,
                observation,
                at,
                ..
            } => is_target(target) && is_id(observation) && is_pixel(at),
            Call::Drag {
                target,
                observation,
                from,
                to,
                ..
            } => is_target(target) && is_id(observation) && is_pixel(from) && is_pixel(to),
        };
        holds.then_some(call)
    }

    /// What it is of, where it is of something.
    pub fn target(&self) -> Option<&str> {
        match self {
            Call::Observe { target, .. }
            | Call::Evidence { target, .. }
            | Call::Click { target, .. }
            | Call::Type { target, .. }
            | Call::Key { target, .. }
            | Call::Scroll { target, .. }
            | Call::Drag { target, .. } => Some(target),
            Call::Status {} | Call::Release {} | Call::Request { .. } | Call::Launch { .. } => None,
        }
    }

    /// Whether an input asks to be sent with its app brought forward.
    pub fn foreground(&self) -> bool {
        match self {
            Call::Click { foreground, .. }
            | Call::Type { foreground, .. }
            | Call::Key { foreground, .. }
            | Call::Scroll { foreground, .. }
            | Call::Drag { foreground, .. } => *foreground == Some(true),
            _ => false,
        }
    }
}

/// The person's answer to a task that asked: yes lets it use any app, foreground input and the display it may share, for
/// its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub request_id: String,
    pub allow: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    /// In base64.
    pub data: String,
    pub mime_type: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
}

/// What a call came to, or why it didn't, in words for the task's lead.
pub type Done = Result<Said, String>;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ID: &str = "12345678-1234-1234-1234-123456789abc";

    #[test]
    fn a_call_is_read_as_the_runtime_reads_it() {
        for (value, reads) in [
            (json!({ "op": "status" }), true),
            (json!({ "op": "status", "extra": 1 }), false),
            (json!({ "op": "request", "reason": "Read it" }), true),
            (json!({ "op": "request", "reason": "" }), false),
            (json!({ "op": "request", "reason": "a\0" }), false),
            (json!({ "op": "observe", "target": "desktop" }), true),
            (json!({ "op": "observe", "target": "Notes" }), false),
            (
                json!({ "op": "observe", "target": ID, "screenshot": null }),
                false,
            ),
            (
                json!({ "op": "click", "target": ID, "observation": ID, "at": { "element": "e4" } }),
                true,
            ),
            (
                json!({ "op": "click", "target": ID, "observation": ID, "at": { "element": "e0" } }),
                false,
            ),
            (
                json!({ "op": "click", "target": ID, "observation": ID, "at": { "x": 1, "y": 2 } }),
                true,
            ),
            (
                json!({ "op": "click", "target": ID, "observation": ID, "at": { "x": 1, "y": 2, "z": 3 } }),
                false,
            ),
            (
                json!({ "op": "click", "target": ID, "observation": ID, "at": { "x": 1.5, "y": 2 } }),
                false,
            ),
            (
                json!({ "op": "click", "target": ID, "observation": ID, "at": { "x": 40000, "y": 2 } }),
                false,
            ),
            (
                json!({ "op": "key", "target": "desktop", "observation": ID, "keys": ["cmd", "space"] }),
                true,
            ),
            (
                json!({ "op": "key", "target": "desktop", "observation": ID, "keys": [] }),
                false,
            ),
            (
                json!({ "op": "key", "target": "desktop", "observation": ID, "keys": ["a b"] }),
                false,
            ),
            (json!({ "op": "erase" }), false),
            (json!("status"), false),
        ] {
            assert_eq!(Call::of(&value).is_some(), reads, "{value}");
        }
    }

    #[test]
    fn an_owner_is_a_tasks_turn() {
        let task = format!("task_{}", "a".repeat(32));
        let owner = json!({ "taskId": task, "sessionId": "s", "threadId": "t", "turnId": "u", "title": "Do it" });
        assert!(Owner::of(&owner).is_some());
        let mut other = owner.clone();
        other["taskId"] = json!("task_1");
        assert_eq!(Owner::of(&other), None);
        other = owner;
        other["title"] = json!("");
        assert_eq!(Owner::of(&other), None);
    }
}
