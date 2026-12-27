//! A merge bound for its branch's merge queue is in it from just after the press, wherever it shows: the press plays
//! through at once, and the runtime's read catches up behind it (The UI is instant). Its timing, from the press, is
//! useTask's (`data/mergeQueuing.test.tsx`).

mod support;

use std::collections::HashSet;
use std::sync::Arc;

use althar_contract::{BoardTask, ChangeSummary, TaskPhase};
use althar_store::testing::{BoardTask as Card, board_task};
use althar_window::data::merges::{
    MERGE_QUEUE_STEP, MERGING_STEP, Merge, MergeStanding, Merges, QUEUES_AFTER, ShownTask,
    as_merging, merge_standing_of, merges_through_queue,
};
use serde_json::{Value, json};

use support::opened;

/// `fixtures.change`: the default pull request, with `over` laid over it.
fn change(over: Value) -> ChangeSummary {
    let mut base = json!({
        "product": "github", "number": 12, "title": "Add a retry",
        "url": "https://github.com/kestrel/api/pull/12", "state": "open", "draft": true,
        "noun": "pull request", "short": "PR", "prefix": "#", "repository": "kestrel/api",
        "slug": null, "additions": 12, "deletions": 3, "changedFiles": 2, "head": "abc123",
        "checks": {
            "outcome": "failed", "passed": 1, "failed": 1, "running": 0, "total": 2,
            "failing": ["test"],
            "list": [
                { "name": "test", "state": "failed", "summary": "2 failed" },
                { "name": "lint", "state": "passed", "summary": null },
            ],
        },
        "listening": true, "localHead": null, "unpushed": 0, "diverged": null,
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn bound() -> ChangeSummary {
    change(json!({ "draft": false, "needs": [{ "kind": "merge_queue", "state": "met" }] }))
}

fn plain() -> ChangeSummary {
    change(json!({ "draft": false }))
}

fn ready(id: &str, change: &ChangeSummary) -> BoardTask {
    let mut task = board_task(Card {
        id,
        thread_id: &format!("th-{id}"),
        title: "A task",
        created_at: "2026-11-18T20:00:00.000Z",
        settled_at: None,
    });
    task["phase"] = json!("ready");
    task["change"] = serde_json::to_value(change).unwrap();
    serde_json::from_value(task).expect("a board task")
}

fn set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn steps(tasks: &[Arc<BoardTask>]) -> Vec<(TaskPhase, Option<String>)> {
    tasks
        .iter()
        .map(|task| (task.phase, task.step.clone()))
        .collect()
}

#[test]
fn goes_through_its_queue_where_its_host_said_its_branch_merges_through_one() {
    assert!(merges_through_queue(Some(&bound())));
    assert!(!merges_through_queue(Some(&plain())));
    assert!(!merges_through_queue(None));
}

#[test]
fn stands_in_its_queue_once_the_press_is_answered_though_its_read_still_says_open() {
    let bound = bound();
    assert_eq!(
        merge_standing_of(Some(&bound), true, false, false),
        Some(MergeStanding::Merging)
    );
    assert_eq!(
        merge_standing_of(Some(&bound), true, false, true),
        Some(MergeStanding::Queued)
    );
    // Not pressed, or merged meanwhile, the read says where it stands.
    assert_eq!(merge_standing_of(Some(&bound), false, false, true), None);
    let merged = change(
        json!({ "draft": false, "state": "merged", "needs": [{ "kind": "merge_queue", "state": "met" }] }),
    );
    assert_eq!(
        merge_standing_of(Some(&merged), true, false, true),
        Some(MergeStanding::Merged)
    );
    // A bypass of its queue merges it straight.
    let queued = change(
        json!({ "draft": false, "queued": true, "needs": [{ "kind": "merge_queue", "state": "met" }] }),
    );
    assert_eq!(
        merge_standing_of(Some(&queued), true, true, true),
        Some(MergeStanding::Merging)
    );
}

#[test]
fn is_at_work_in_its_merge_queue_on_the_board_not_merging_from_just_after_the_press() {
    let tasks = [ready("t1", &bound()), ready("t2", &plain())];
    let merging = set(&["t1", "t2"]);
    let steps_of = |tasks: &[Arc<BoardTask>]| -> Vec<Option<String>> {
        tasks.iter().map(|task| task.step.clone()).collect()
    };
    assert_eq!(
        steps_of(&as_merging(&tasks, &merging, &HashSet::new())),
        [Some(MERGING_STEP.to_owned()), Some(MERGING_STEP.to_owned())]
    );
    assert_eq!(
        steps(&as_merging(&tasks, &merging, &set(&["t1"]))),
        [
            (TaskPhase::Running, Some(MERGE_QUEUE_STEP.to_owned())),
            (TaskPhase::Running, Some(MERGING_STEP.to_owned())),
        ]
    );
    // Its press refused, it is the person's again: no longer merging, nor in a queue.
    let phases: Vec<_> = as_merging(&tasks, &HashSet::new(), &set(&["t1"]))
        .iter()
        .map(|task| task.phase)
        .collect();
    assert_eq!(phases, [TaskPhase::Ready, TaskPhase::Ready]);
}

#[test]
fn leaves_the_boards_merging_once_a_read_had_it_in_its_queue_and_the_queue_took_it_out_merge_still_unanswered()
 {
    // Merge answers its press for a moment (QUEUES_AFTER) before it shows in its queue: that moment is the clock's.
    let opened = opened();
    opened.calls.hold("Merge");
    let merges = Merges::new(&opened.scope);
    let bound = bound();
    let shown = |read: &ChangeSummary| {
        [ShownTask {
            task_id: "t1".into(),
            change: Some(read.clone()),
        }]
    };
    merges.merge(
        &opened.workspace.calls().clone(),
        Merge {
            task_id: "t1".into(),
            head: bound.head.clone().unwrap_or_default(),
            url: Some(bound.url.clone()),
            ..Default::default()
        },
    );
    opened.runtime.run();
    assert!(merges.merging(&shown(&bound)).merging.contains("t1"));
    opened.runtime.adjust(QUEUES_AFTER);
    assert!(merges.merging(&shown(&bound)).queuing.contains("t1"));
    // A read has it in its queue: the board's own queue step says so (queuedToMerge), not the press.
    let queued = change(
        json!({ "draft": false, "queued": true, "needs": [{ "kind": "merge_queue", "state": "met" }] }),
    );
    assert!(!merges.merging(&shown(&queued)).merging.contains("t1"));
    // The queue takes it out, Merge unanswered: the person's, in Needs you, not at work merging.
    let out = merges.merging(&shown(&bound));
    assert!(!out.merging.contains("t1"));
    assert!(!out.queuing.contains("t1"));
    assert_eq!(
        as_merging(&[ready("t1", &bound)], &out.merging, &HashSet::new())[0].phase,
        TaskPhase::Ready
    );
    opened.calls.let_go("Merge");
    opened.runtime.run();
}
