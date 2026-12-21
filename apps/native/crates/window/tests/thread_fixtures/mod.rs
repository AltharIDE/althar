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

// What the thread's block tests build besides what the items' tests do (the renderer's `tests/fixtures.ts`' `items`).

/// An instant `seconds` after the fixtures' `NOW`, as the wire says it.
pub fn after(seconds: f64) -> String {
    let now: jiff::Timestamp = NOW.parse().expect("an instant");
    let at = now
        .checked_add(jiff::SignedDuration::from_millis((seconds * 1000.0) as i64))
        .expect("an instant");
    at.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// The same item written `seconds` after it was (`later`).
pub fn later(item_: &ThreadItem, seconds: f64) -> ThreadItem {
    let written = serde_json::to_value(item_).unwrap()["createdAt"]
        .as_str()
        .unwrap()
        .to_owned();
    let from: jiff::Timestamp = written.parse().expect("an instant");
    let to = from
        .checked_add(jiff::SignedDuration::from_millis((seconds * 1000.0) as i64))
        .expect("an instant");
    with(
        item_,
        json!({ "createdAt": to.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string() }),
    )
}

/// The same item, written at an instant.
pub fn written(item_: &ThreadItem, at: &str) -> ThreadItem {
    with(item_, json!({ "createdAt": at }))
}

/// An agent's message, by agent.
pub fn says_as(text: &str, agent: &str) -> ThreadItem {
    item(base(
        "agent_message",
        Some(agent),
        json!({ "text": text, "pictures": [], "files": [] }),
    ))
}

/// An agent's thought, by agent.
pub fn thinks_as(text: &str, agent: &str) -> ThreadItem {
    item(base(
        "agent_thought",
        Some(agent),
        json!({ "text": text, "pictures": [], "files": [] }),
    ))
}

/// A plan, from its entries' text and status.
pub fn plan(entries: &[(&str, &str)]) -> ThreadItem {
    plan_as(entries, "claude-code")
}

/// A plan by an agent.
pub fn plan_as(entries: &[(&str, &str)], agent: &str) -> ThreadItem {
    let entries: Vec<Value> = entries
        .iter()
        .map(|(content, status)| json!({ "content": content, "status": status }))
        .collect();
    item(base("plan", Some(agent), json!({ "entries": entries })))
}

/// A notice: the agent's, at the info level, unless told otherwise.
pub fn notice(content: Value, agent: Option<&str>) -> ThreadItem {
    item(base(
        "notice",
        agent,
        merged(
            json!({ "source": "agent", "severity": "info", "description": null }),
            content,
        ),
    ))
}

/// A step's result: its implementation, by default.
pub fn step(content: Value) -> ThreadItem {
    item(base(
        "step_result",
        None,
        merged(
            json!({
                "step": "implement", "round": 0, "summary": "Added the retry.", "verdict": null, "findings": [],
                "built": null, "evidence": [], "unverified": null, "agentId": null, "change": null,
            }),
            content,
        ),
    ))
}

/// News from the code host: a comment, by default.
pub fn arrival(content: Value) -> ThreadItem {
    item(base(
        "arrival",
        None,
        merged(
            json!({
                "source": "github", "kind": "comment", "from": "dana", "where": "PR #12", "text": "Seconds or a date?",
                "verdict": null, "path": null, "line": null, "passed": null, "failed": null, "failing": [], "logs": [],
                "url": null, "outsider": false,
            }),
            content,
        ),
    ))
}

/// A merge card with four pull requests, by default.
pub fn merge_line(content: Value) -> ThreadItem {
    let row = |number: u32, title: &str, state: &str| json!({ "number": number, "title": title, "url": format!("https://github.com/kestrel/api/pull/{number}"), "state": state });
    item(base(
        "merge_line",
        None,
        merged(
            json!({
                "key": "github:kestrel/api main", "branch": null,
                "rows": [
                    row(778, "Follow-up PRs say what they do", "merged"),
                    row(783, "The model picker shows a change at once", "queued"),
                    row(773, "Board cards show handed-back pictures", "checks"),
                    row(779, "A queued task can be held", "waiting"),
                ],
            }),
            content,
        ),
    ))
}

/// A task's card, as the coordinator's thread has it (`card`).
pub fn task_card() -> Value {
    json!({
        "taskId": "t1", "threadId": "th1", "title": "Add a retry", "slug": "add-a-retry", "phase": "planned",
        "kind": "change",
        "plan": {
            "id": "pln1",
            "steps": [
                { "key": "implement", "agentId": "claude-code", "model": null, "skipped": false },
                { "key": "review", "agentId": "codex", "model": null, "skipped": false },
            ],
            "startsAt": "2026-09-29T12:00:20.000Z", "reason": "It knows the code.", "end": null,
        },
        "issue": null, "change": null, "step": null, "summary": null, "lead": "claude-code", "leadModel": null,
        "leadEffort": null, "branch": "althar/add-a-retry", "startedAt": null, "waits": null, "queued": null,
    })
}

/// A task's card as an item.
pub fn card(content: Value) -> ThreadItem {
    item(base("task", None, content))
}

/// An automation's card in the coordinator's thread: proposed, by default.
pub fn automation(content: Value, id: &str) -> ThreadItem {
    let mut value = base(
        "automation",
        None,
        merged(
            json!({
                "automationId": "auto1",
                "definition": {
                    "name": "Morning review",
                    "prompt": "Review the pull requests opened since yesterday by anyone but me.",
                    "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" },
                    "zone": "Europe/London",
                    "lead": { "agentId": "claude-code", "model": null, "effort": null },
                    "work": { "kind": "review" }, "allowEverything": true, "minutes": 45, "late": "once",
                },
                "was": null, "ask": null, "state": "proposed", "nextAt": null,
            }),
            content,
        ),
    );
    value["id"] = json!(id);
    item(value)
}

/// Pictures the lead showed the person (`show_pictures`), each with its caption.
pub fn shows(pictures: Value) -> ThreadItem {
    item(base(
        "pictures",
        Some("claude-code"),
        json!({ "pictures": pictures }),
    ))
}

/// Althar setting up the task's worktree: under way, by default.
pub fn setup(content: Value) -> ThreadItem {
    item(base(
        "setup",
        None,
        merged(
            json!({
                "repository": "kestrel", "command": "bun install --frozen-lockfile", "kept": false,
                "startedAt": NOW, "ended": null,
            }),
            content,
        ),
    ))
}

/// An agent's change to a setting: done, by default.
pub fn setting(content: Value, id: Option<&str>) -> ThreadItem {
    let mut value = base(
        "setting",
        None,
        merged(
            json!({
                "changeId": "change1", "section": "althar/plans-and-reviews", "title": "Plans and reviews",
                "project": null,
                "moves": [{ "key": "rounds", "label": "Review rounds", "before": "3", "after": "5", "changes": ["Review rounds: 3 → 5"] }],
                "by": { "kind": "coordinator", "taskId": null, "title": null }, "loosens": false, "words": null,
                "why": null, "state": "done", "said": null,
            }),
            content,
        ),
    );
    if let Some(id) = id {
        value["id"] = json!(id);
    }
    item(value)
}

/// An instant `minutes` after noon UTC on 15 October 2026, as the rounds' tests count it (`at`).
pub fn at_min(minutes: i64) -> String {
    let noon: jiff::Timestamp = "2026-10-15T12:00:00.000Z".parse().expect("an instant");
    noon.checked_add(jiff::SignedDuration::from_secs(minutes * 60))
        .expect("an instant")
        .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// The same item, written `minutes` after noon (`when`).
pub fn when(item_: &ThreadItem, minutes: i64) -> ThreadItem {
    written(item_, &at_min(minutes))
}
