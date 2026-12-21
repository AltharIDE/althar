//! Running is in the order the board has it, the oldest first, until the person picks Status from the menu on its head:
//! then cards stand by what each says, those that say the same together, at work first, each where it stood among them.
//! The pick is kept across launches (the renderer's `runningOrder.test.tsx`).
#![cfg(feature = "wip-board")]

mod board_fixtures;

use std::collections::HashSet;
use std::sync::Arc;

use althar_window::features::board::cards::running_in;
use althar_window::features::board::lanes::{RunningOrder, Task, lanes_of};
use althar_window::features::board::running_order::{keep_running_order, running_order};
use althar_window::state::Saved;
use board_fixtures::{board_of, task as base_task};
use serde_json::{Value, json};

fn task(task_id: &str, with: Value) -> Task {
    let mut merged = json!({
        "taskId": task_id, "threadId": format!("th-{task_id}"), "title": format!("Task {task_id}"), "slug": task_id,
        "phase": "running", "step": "implement", "startedAt": "2026-10-01T09:00:00.000Z",
    });
    if let (Some(base), Some(with)) = (merged.as_object_mut(), with.as_object()) {
        base.extend(with.clone());
    }
    Arc::new(base_task(merged))
}

fn wait() -> Value {
    json!({
        "reason": "Waiting for the deploy", "deadline": "2026-10-01T12:00:00.000Z", "lastCheck": null,
        "nextCheck": "2026-10-01T10:05:00.000Z", "error": null,
    })
}

fn ids(tasks: &[Task]) -> Vec<&str> {
    tasks.iter().map(|one| one.task_id.as_str()).collect()
}

#[test]
fn puts_what_is_at_work_first_then_what_waits_outside_then_what_is_paused_each_keeping_its_place() {
    // Oldest first: one paused for a usage limit, one at work, one waiting on its checks, another at work.
    let board = board_of(
        [
            task(
                "paused",
                json!({ "continues": false, "waits": { "agentId": "claude-code", "until": "2026-10-01T11:00:00.000Z" } }),
            ),
            task("first", json!({})),
            task("outside", json!({ "externalWait": wait() })),
            task("second", json!({})),
        ]
        .iter()
        .map(|one| (**one).clone())
        .collect(),
        Vec::new(),
    );
    let lanes = lanes_of(&board, &HashSet::new(), &HashSet::new());
    assert_eq!(
        ids(&running_in(&lanes.running, RunningOrder::Oldest)),
        ["paused", "first", "outside", "second"]
    );
    assert_eq!(
        ids(&running_in(&lanes.running, RunningOrder::Status)),
        ["first", "second", "outside", "paused"]
    );
}

#[test]
fn groups_a_lane_of_cards_that_are_all_running_by_what_each_says_at_work_then_waiting_then_the_persons_stopped_last()
 {
    let mix = vec![
        task("stopped", json!({ "phase": "stopped" })),
        task("queue", json!({ "step": "merge_queue" })),
        task("review-a", json!({ "step": "review" })),
        task(
            "unsent",
            json!({ "conflictUnsent": "Its lead is signed out." }),
        ),
        task("checks-a", json!({ "step": "checks_running" })),
        task("implement-a", json!({})),
        task("queued", json!({ "queued": { "busy": 2, "atOnce": 2 } })),
        task("merging", json!({ "step": "merging" })),
        task("settle", json!({ "step": "settle" })),
        task("on-merge", json!({ "step": "publish", "shipAt": "merge" })),
        task("outside", json!({ "externalWait": wait() })),
        task("conflict", json!({ "step": "conflict" })),
        task("working", json!({ "kind": "plain", "step": null })),
        task("implement-b", json!({})),
        task("checks-b", json!({ "step": "checks_running" })),
        task("setting-up", json!({ "settingUp": "install" })),
        task("review-b", json!({ "step": "review" })),
    ];
    assert_eq!(
        ids(&running_in(&mix, RunningOrder::Status)),
        [
            "setting-up",
            "implement-a",
            "implement-b",
            "working",
            "review-a",
            "settle",
            "review-b",
            "conflict",
            "merging",
            "checks-a",
            "checks-b",
            "on-merge",
            "queue",
            "queued",
            "outside",
            "unsent",
            "stopped",
        ]
    );
    assert_eq!(running_in(&mix, RunningOrder::Oldest), mix);
}

#[test]
fn sorts_from_the_menu_on_runnings_head_at_once_and_keeps_the_pick_for_the_next_board() {
    // The menu is the view's; what it does is the order, and the pick kept (`running_order`).
    let mixed = vec![
        task("checks-a", json!({ "step": "checks_running" })),
        task("review-a", json!({ "step": "review" })),
        task("implement-a", json!({})),
        task("checks-b", json!({ "step": "checks_running" })),
        task("review-b", json!({ "step": "review" })),
        task("implement-b", json!({})),
    ];
    let saved = Saved::in_memory();
    assert_eq!(running_order(&saved), RunningOrder::Oldest);
    assert_eq!(
        ids(&running_in(&mixed, running_order(&saved))),
        [
            "checks-a",
            "review-a",
            "implement-a",
            "checks-b",
            "review-b",
            "implement-b"
        ]
    );
    keep_running_order(&saved, RunningOrder::Status);
    let by_status = [
        "implement-a",
        "implement-b",
        "review-a",
        "review-b",
        "checks-a",
        "checks-b",
    ];
    assert_eq!(ids(&running_in(&mixed, running_order(&saved))), by_status);
    // The next board reads the pick kept.
    assert_eq!(running_order(&saved), RunningOrder::Status);
}
