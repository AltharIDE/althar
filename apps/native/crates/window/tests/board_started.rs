//! Where a started task stands, in the board's words (`features/board/started.ts`; the renderer's
//! `startedTasks.test.tsx`, its cases of `standsOf`: the chip as it is drawn is the thread's).
#![cfg(feature = "wip-board")]

mod board_fixtures;

use althar_contract::{BoardCall, BoardTask};
use althar_window::features::board::started::{Stands, StartedTone, stands_of};
use althar_window::shared::tasks::TaskStatus;
use board_fixtures::{call, change_json, over, task};
use serde_json::{Value, json};

const NOW: &str = "2026-10-01T10:00:00.000Z";

fn name(id: Option<&str>) -> String {
    id.unwrap_or_default().to_owned()
}

fn child(with: Value) -> BoardTask {
    task(over(
        json!({
            "taskId": "c1", "threadId": "thc1", "title": "Review after merge: major only, or skipped, as a setting",
            "slug": "review-after-merge", "state": "open", "lead": "claude-code", "leadModel": "claude-opus-5-5",
            "startedBy": { "taskId": "p1", "slug": "prototype", "title": "Prototype: the small change card", "threadId": "thp1" },
        }),
        with,
    ))
}

fn passing() -> Value {
    change_json(json!({
        "draft": false,
        "checks": { "outcome": "passed", "passed": 2, "failed": 0, "running": 0, "total": 2, "failing": [], "list": [] },
    }))
}

fn permission() -> BoardCall {
    call(json!({
        "reason": "", "taskId": "c1", "threadId": "thc1", "taskTitle": "x", "taskSlug": "x",
    }))
}

fn stands(work: &BoardTask, call: Option<&BoardCall>) -> Stands {
    stands_of(work, call, NOW, &name)
}

fn plain(tone: StartedTone, word: &str, detail: Option<&str>) -> Stands {
    Stands {
        tone,
        word: word.to_owned(),
        detail: detail.map(str::to_owned),
    }
}

#[test]
fn says_a_phase_even_before_its_plan_call_or_pull_request_is_available() {
    for (phase, word) in [
        ("drafting", "Drafting"),
        ("planned", "Planned"),
        ("waiting", "Needs you"),
        ("ready", "Ready to accept"),
        ("kept", "Kept for later"),
        ("stopped", "Stopped"),
    ] {
        let state = stands(
            &child(json!({ "phase": phase, "plan": null, "change": null })),
            None,
        );
        assert_eq!(state.word, word);
        if phase == "planned" {
            assert_eq!(state.detail.as_deref(), Some("Starts when you say"));
        }
        if phase == "waiting" || phase == "ready" {
            assert_eq!(state.detail, None);
        }
    }
}

#[test]
fn says_only_the_reason_where_its_parents_lead_stopped_it_and_folded_in_where_its_work_went_into_another_task()
 {
    let parent = json!({ "threadId": "thp1", "title": "Prototype: the small change card" });
    let stopped = |more: Value| {
        let mut base = json!({ "by": "althar", "at": NOW });
        if let (Some(base), Some(more)) = (base.as_object_mut(), more.as_object()) {
            base.extend(more.clone());
        }
        stands(&child(json!({ "phase": "stopped", "stopped": base })), None)
    };
    assert_eq!(
        stopped(json!({ "who": "lead", "lead": parent, "why": "Done in this task instead." })),
        plain(
            StartedTone::Status(TaskStatus::Stopped),
            "Stopped",
            Some("Done in this task instead")
        )
    );
    assert_eq!(
        stopped(json!({ "who": "lead", "lead": parent, "why": "Asked to.", "into": parent })),
        plain(StartedTone::Status(TaskStatus::Done), "Folded in", None)
    );
    // Another task's lead is named, as the board names it.
    assert_eq!(
        stopped(json!({ "who": "lead", "lead": { "threadId": "tho", "title": "Other" }, "why": "Asked to." }))
            .detail
            .as_deref(),
        Some("Stopped by Other: Asked to")
    );
}

#[test]
fn counts_down_while_its_plan_waits_to_start_and_says_it_is_held_when_it_does_not() {
    let plan = |starts_at: Value| json!({ "id": "pln1", "steps": [], "startsAt": starts_at, "reason": "It knows the code.", "end": null });
    let planned =
        child(json!({ "phase": "planned", "plan": plan(json!("2026-10-01T10:00:18.000Z")) }));
    assert_eq!(
        stands(&planned, None),
        plain(
            StartedTone::Status(TaskStatus::Queued),
            "Planned",
            Some("Starts in 18s")
        )
    );
    assert_eq!(
        stands(
            &child(json!({ "phase": "held", "plan": plan(Value::Null) })),
            None
        )
        .word,
        "Held"
    );
}

#[test]
fn says_working_while_it_runs_and_its_pull_request_with_its_checks_once_it_has_one() {
    assert_eq!(
        stands(&child(json!({ "phase": "running", "kind": "plain" })), None),
        plain(StartedTone::Status(TaskStatus::Running), "Working", None)
    );
    let open = stands(
        &child(json!({ "phase": "running", "change": passing() })),
        None,
    );
    assert_eq!(open.tone, StartedTone::Status(TaskStatus::Running));
    assert!(
        open.detail
            .is_some_and(|detail| detail.starts_with("#12 · "))
    );
}

#[test]
fn says_it_needs_you_and_why() {
    assert_eq!(
        stands(&child(json!({ "phase": "waiting" })), Some(&permission())),
        plain(
            StartedTone::Status(TaskStatus::Yours),
            "Needs you",
            Some("Permission")
        )
    );
}

#[test]
fn says_it_is_ready_to_accept_with_its_pull_request_open_and_its_checks() {
    let ready = stands(
        &child(json!({ "phase": "ready", "change": passing() })),
        None,
    );
    assert_eq!(ready.tone, StartedTone::Status(TaskStatus::Yours));
    assert_eq!(ready.word, "Ready to accept");
    assert!(
        ready
            .detail
            .is_some_and(|detail| detail.starts_with("#12 · "))
    );
}

#[test]
fn says_it_merged_was_done_or_was_abandoned() {
    let mut merged = passing();
    merged["state"] = json!("merged");
    assert_eq!(
        stands(
            &child(json!({ "phase": "settled", "state": "done", "change": merged })),
            None
        ),
        plain(StartedTone::Merged, "Merged", Some("#12"))
    );
    assert_eq!(
        stands(
            &child(json!({ "phase": "settled", "state": "done", "kind": "plain" })),
            None
        ),
        plain(StartedTone::Status(TaskStatus::Done), "Done", None)
    );
    assert_eq!(
        stands(
            &child(json!({ "phase": "settled", "state": "abandoned" })),
            None
        ),
        plain(StartedTone::Abandoned, "Abandoned", None)
    );
}
