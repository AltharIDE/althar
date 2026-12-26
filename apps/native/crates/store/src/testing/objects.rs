//! Objects in the workspace's shape, every field the contract asks for, for a fake workspace and the tests of a client: a
//! task's card, a project's own, a message in a thread, a project as listed, and a call that waits on the person. What
//! a test doesn't say is what a task just made has. Each is the JSON the workspace sends; `object` reads it as the store
//! does.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::wire::{FeedObject, KeptObject};

/// An object as the store reads it from the workspace's JSON.
pub fn object(value: Value) -> FeedObject {
    match FeedObject::from_json(value) {
        Ok(Some(object)) => object,
        Ok(None) => panic!("an object of a kind the store doesn't know"),
        Err(why) => panic!("an object the store can't read: {why}"),
    }
}

/// A kept object, read from its JSON.
pub fn kept_object(value: Value) -> Arc<KeptObject> {
    match object(value) {
        FeedObject::Kept(object) => object,
        FeedObject::Gone(_) => panic!("a gone object, where one that shows was meant"),
    }
}

fn slug(title: &str) -> String {
    let mut slug = String::with_capacity(title.len());
    let mut run = false;
    for letter in title.chars().flat_map(char::to_lowercase) {
        if letter.is_ascii_lowercase() || letter.is_ascii_digit() {
            slug.push(letter);
            run = false;
        } else if !run {
            slug.push('-');
            run = true;
        }
    }
    slug
}

/// A task as its board shows it: open, or settled where it says when.
pub struct BoardTask<'a> {
    pub id: &'a str,
    pub thread_id: &'a str,
    pub title: &'a str,
    pub created_at: &'a str,
    pub settled_at: Option<&'a str>,
}

pub fn board_task(input: BoardTask<'_>) -> Value {
    let open = input.settled_at.is_none();
    json!({
        "taskId": input.id,
        "threadId": input.thread_id,
        "title": input.title,
        "slug": slug(input.title),
        "phase": if open { "running" } else { "settled" },
        "kind": "plain",
        "plan": null,
        "issue": null,
        "change": null,
        "step": null,
        "summary": null,
        "lead": null,
        "leadModel": null,
        "leadEffort": null,
        "branch": null,
        "startedAt": null,
        "waits": null,
        "queued": null,
        "state": if open { "open" } else { "done" },
        "createdAt": input.created_at,
        "settledAt": input.settled_at,
        "changed": null,
        "here": [],
    })
}

/// A task's card, where the workspace's order stood as it was made: on Home and its board's open cards until it
/// settles.
pub fn task_card(project_id: &str, at: i64, task: Value, calls: Vec<Value>) -> Value {
    let settled = !task["settledAt"].is_null();
    json!({
        "kind": "card",
        "id": task["taskId"],
        "projectId": project_id,
        "at": at,
        "task": task,
        "calls": calls,
        "onHome": !settled,
        "settled": settled,
        "turnsAt": null,
    })
}

/// A project's own card, by the project's id: the calls of no task, which the workspace doesn't put on Workspace
/// itself.
pub fn own_card(project_id: &str, at: i64, calls: Vec<Value>) -> Value {
    json!({
        "kind": "card",
        "id": project_id,
        "projectId": project_id,
        "at": at,
        "task": null,
        "calls": calls,
        "onHome": false,
        "settled": false,
        "turnsAt": null,
    })
}

/// A call that waits on the person: a question, in a task's thread, or the coordinator's for none.
pub fn question(
    id: &str,
    thread_id: &str,
    task_id: Option<&str>,
    created_at: Option<&str>,
) -> Value {
    json!({
        "id": id,
        "kind": "question",
        "title": "A question",
        "reason": "",
        "command": null,
        "stuck": null,
        "createdAt": created_at.unwrap_or("2026-01-01T00:00:00.000Z"),
        "taskId": task_id,
        "threadId": thread_id,
        "taskTitle": null,
        "taskSlug": null,
    })
}

/// A message the person said in a thread, or one taken back (`withdrawn`), which takes no place on its page.
pub fn message(
    id: &str,
    thread_id: &str,
    sequence: i64,
    at: i64,
    text: &str,
    withdrawn: bool,
) -> Value {
    json!({
        "kind": "item",
        "id": id,
        "threadId": thread_id,
        "at": at,
        "item": {
            "id": id,
            "sequence": sequence,
            "agentId": null,
            "createdAt": "2026-01-01T00:00:00.000Z",
            "kind": "user_message",
            "content": { "text": text, "links": [], "pictures": [], "files": [] },
            "input": if withdrawn { json!({ "state": "withdrawn", "interrupting": false }) } else { Value::Null },
        },
    })
}

/// A project as the projects list it, with how many tasks it settled.
pub fn listed_project(
    id: &str,
    at: i64,
    name: &str,
    coordinator_thread_id: Option<&str>,
    settled_total: i64,
) -> Value {
    json!({
        "kind": "project",
        "id": id,
        "at": at,
        "project": {
            "id": id,
            "name": name,
            "slug": slug(name),
            "ink": "clay",
            "lastWorkAt": null,
            "repository": null,
            "repositories": [],
            "worktrees": null,
            "tasks": 0,
            "running": 0,
            "yours": 0,
            "working": 0,
            "usageLimit": "wait",
            "rotateAccounts": false,
            "onlyAccounts": null,
            "coordinatorThreadId": coordinator_thread_id,
        },
        "settledTotal": settled_total,
    })
}

/// The words of a message, as an item shows them; none for any other item.
pub fn words_of(object: &KeptObject) -> Option<&str> {
    let item = object.item()?;
    if item.get("kind")?.as_str()? != "user_message" {
        return None;
    }
    item.get("content")?.get("text")?.as_str()
}
