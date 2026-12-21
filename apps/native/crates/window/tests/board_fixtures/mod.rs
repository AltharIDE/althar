//! What the board's and Home's tests stand on (the renderer's `tests/fixtures.ts`: `card`, `change`, and the board
//! test's `task`, `permission` and `board`).

#![allow(dead_code)]

use althar_contract::{BoardCall, BoardSnapshot, BoardTask, ChangeSummary};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub fn over(mut base: Value, with: Value) -> Value {
    if let (Some(base), Value::Object(with)) = (base.as_object_mut(), with) {
        base.extend(with);
    }
    base
}

pub fn decoded<T: DeserializeOwned>(json: Value) -> T {
    serde_json::from_value(json).unwrap_or_else(|error| panic!("a fixture: {error}"))
}

/// A task's card (`card`), as the board's test makes it a task (`task`).
pub fn task_json(with: Value) -> Value {
    over(
        json!({
            "taskId": "t1", "threadId": "th1", "title": "Add a retry", "slug": "add-a-retry", "phase": "planned",
            "kind": "change",
            "plan": {
                "id": "pln1",
                "steps": [
                    { "key": "implement", "agentId": "claude-code", "model": null, "skipped": false },
                    { "key": "review", "agentId": "codex", "model": null, "skipped": false },
                ],
                "startsAt": "2026-10-01T10:00:20.000Z",
                "reason": "It knows the code.",
                "end": null,
            },
            "issue": null, "change": null, "step": null, "summary": null, "lead": "claude-code", "leadModel": null,
            "leadEffort": null, "branch": "althar/add-a-retry", "startedAt": null, "waits": null, "queued": null,
            "state": "open", "createdAt": "2026-10-01T09:00:00.000Z", "settledAt": null, "changed": null, "here": [],
        }),
        with,
    )
}

pub fn task(with: Value) -> BoardTask {
    decoded(task_json(with))
}

pub fn change_json(with: Value) -> Value {
    over(
        json!({
            "product": "github", "number": 12, "title": "Add a retry",
            "url": "https://github.com/kestrel/api/pull/12", "state": "open", "draft": true, "noun": "pull request",
            "short": "PR", "prefix": "#", "repository": "kestrel/api", "slug": null, "additions": 12, "deletions": 3,
            "changedFiles": 2, "head": "abc123",
            "checks": {
                "outcome": "failed", "passed": 1, "failed": 1, "running": 0, "total": 2, "failing": ["test"],
                "list": [
                    { "name": "test", "state": "failed", "summary": "2 failed" },
                    { "name": "lint", "state": "passed", "summary": null },
                ],
            },
            "listening": true, "localHead": null, "unpushed": 0, "diverged": null,
        }),
        with,
    )
}

pub fn change(with: Value) -> ChangeSummary {
    decoded(change_json(with))
}

pub fn call_json(with: Value) -> Value {
    over(
        json!({
            "id": "a1", "kind": "permission", "title": "Run make deploy",
            "reason": "Deploying or publishing always asks.", "command": "make deploy", "stuck": null,
            "createdAt": "2026-10-01T09:10:00.000Z", "taskId": "t3", "threadId": "th3", "taskTitle": "Ship it",
            "taskSlug": "ship-it",
        }),
        with,
    )
}

pub fn call(with: Value) -> BoardCall {
    decoded(call_json(with))
}

/// The board test's `permission`.
pub fn permission() -> BoardCall {
    call(json!({}))
}

/// The tasks of a board with one of everything: a plan up next, work running, a call, work ready with and without a
/// pull request, and work settled.
pub fn tasks_json() -> Vec<Value> {
    vec![
        task_json(
            json!({ "taskId": "t1", "threadId": "th1", "title": "Add a retry", "slug": "add-a-retry", "phase": "planned" }),
        ),
        task_json(json!({
            "taskId": "t2", "threadId": "th2", "title": "Fix the limit", "slug": "fix-the-limit", "phase": "running",
            "step": "review", "startedAt": "2026-10-01T09:00:00.000Z",
        })),
        task_json(
            json!({ "taskId": "t3", "threadId": "th3", "title": "Ship it", "slug": "ship-it", "phase": "waiting" }),
        ),
        task_json(json!({
            "taskId": "t4", "threadId": "th4", "title": "Rate-limit refunds", "slug": "rate-limit-refunds",
            "phase": "ready",
            "change": change_json(json!({
                "draft": false,
                "checks": {
                    "outcome": "passed", "passed": 2, "failed": 0, "running": 0, "total": 2, "failing": [],
                    "list": [
                        { "name": "test", "state": "passed", "summary": null },
                        { "name": "lint", "state": "passed", "summary": null },
                    ],
                },
            })),
            "summary": "Retried the call.\nAnd more.",
        })),
        task_json(json!({
            "taskId": "t5", "threadId": "th5", "title": "Tidy the docs", "slug": "tidy-the-docs",
            "branch": "althar/tidy-the-docs", "phase": "ready", "changed": { "files": 2, "add": 9, "del": 4 },
        })),
        task_json(json!({
            "taskId": "t6", "threadId": "th6", "title": "Old work", "slug": "old-work", "phase": "settled",
            "state": "done", "settledAt": "2026-10-01T08:00:00.000Z",
            "change": change_json(json!({ "state": "merged", "number": 7 })),
        })),
        task_json(json!({
            "taskId": "t7", "threadId": "th7", "title": "Given up", "slug": "given-up", "phase": "settled",
            "state": "abandoned", "settledAt": "2026-10-01T07:00:00.000Z",
        })),
    ]
}

pub fn tasks() -> Vec<BoardTask> {
    tasks_json().into_iter().map(decoded).collect()
}

/// A board of these tasks and calls (`board({ tasks, calls })`).
pub fn board_of(tasks: Vec<BoardTask>, calls: Vec<BoardCall>) -> BoardSnapshot {
    decoded(json!({
        "cursor": 3,
        "tasks": serde_json::to_value(tasks).unwrap_or_default(),
        "calls": serde_json::to_value(calls).unwrap_or_default(),
        "settledTotal": 2,
    }))
}

/// The board test's `board()`.
pub fn board() -> BoardSnapshot {
    board_of(tasks(), vec![permission()])
}
