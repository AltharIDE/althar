//! Which lane each task and call goes in (`features/board/lanes.ts`; the renderer's `board.test.tsx`, its cases of
//! the lanes alone).
#![cfg(feature = "wip-board")]

mod board_fixtures;

use std::collections::HashSet;

use althar_contract::{BoardSnapshot, TaskPhase};
use althar_window::features::board::arrived::Arrived;
use althar_window::features::board::lanes::{Lanes, Task, lanes_of, moves_in_line, yours_of};
use althar_window::state::Saved;
use board_fixtures::{board, board_of, permission, task, tasks};
use serde_json::json;

fn lanes(board: &BoardSnapshot) -> Lanes {
    lanes_of(board, &HashSet::new(), &HashSet::new())
}

fn ids(tasks: &[Task]) -> Vec<&str> {
    tasks.iter().map(|work| work.task_id.as_str()).collect()
}

#[test]
fn puts_each_task_and_call_where_it_belongs() {
    let lanes = lanes(&board());
    assert_eq!(ids(&lanes.next), ["t1"]);
    assert_eq!(ids(&lanes.running), ["t2"]);
    // A task waiting on a call is in Needs you, once, with its call: the call isn't a card of its own.
    let waiting: Vec<_> = lanes
        .waiting
        .iter()
        .map(|one| (one.task.task_id.as_str(), one.call.id.as_str()))
        .collect();
    assert_eq!(waiting, [("t3", "a1")]);
    assert!(lanes.calls.is_empty());
    assert_eq!(ids(&lanes.ready), ["t4", "t5"]);
    assert_eq!(ids(&lanes.settled), ["t6", "t7"]);
    assert_eq!(yours_of(&lanes), 3);
}

#[test]
fn keeps_chats_on_scratch_off_the_lanes_until_they_settle() {
    let chat = json!({ "taskId": "t9", "threadId": "th9", "title": "How does retry work?", "slug": "how-retry", "phase": "ready", "scratch": true });
    let working = task(
        json!({ "taskId": "t10", "threadId": "th10", "title": "Looking", "slug": "looking", "phase": "running", "scratch": true }),
    );
    let mut all = tasks();
    all.extend([task(chat.clone()), working]);
    let lanes_with = lanes(&board_of(all, vec![permission()]));
    let mut scratch = ids(&lanes_with.scratch);
    scratch.sort();
    assert_eq!(scratch, ["t10", "t9"]);
    assert!(!ids(&lanes_with.ready).contains(&"t9"));
    assert!(!ids(&lanes_with.running).contains(&"t10"));
    // Settled, a chat leaves Scratch.
    let mut all = tasks();
    all.push(task(board_fixtures::over(
        chat,
        json!({ "phase": "settled", "settledAt": "2026-10-01T10:00:00.000Z" }),
    )));
    assert!(lanes(&board_of(all, vec![permission()])).scratch.is_empty());
}

#[test]
fn keeps_a_task_only_drafted_off_the_board_until_its_plan_comes() {
    let drafted = task(json!({
        "taskId": "t8", "threadId": "th8", "title": "Not planned yet", "slug": "not-planned-yet", "phase": "drafting",
        "state": "draft",
    }));
    let mut all = tasks();
    all.push(drafted);
    let lanes = lanes(&board_of(all, vec![]));
    let shown: Vec<&str> = [
        ids(&lanes.next),
        ids(&lanes.running),
        lanes
            .waiting
            .iter()
            .map(|one| one.task.task_id.as_str())
            .collect(),
        ids(&lanes.stopped),
        ids(&lanes.ready),
        ids(&lanes.kept),
        ids(&lanes.settled),
    ]
    .concat();
    assert!(!shown.contains(&"t8"));
    assert_eq!(yours_of(&lanes), 2);
}

#[test]
fn keeps_a_task_under_way_out_of_needs_you_until_the_call_it_waits_on_is_read_dev_173() {
    let lanes = lanes(&board_of(tasks(), vec![]));
    assert!(lanes.waiting.is_empty());
    let running: Vec<_> = lanes
        .running
        .iter()
        .map(|work| (work.task_id.as_str(), work.phase))
        .collect();
    assert_eq!(
        running,
        [("t2", TaskPhase::Running), ("t3", TaskPhase::Running)]
    );
    assert_eq!(yours_of(&lanes), 2);
}

fn moved(waiting: &[&str], plans: &[&str], id: &str, to: f64) -> Vec<(String, usize)> {
    let owned = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    moves_in_line(&owned(waiting), &owned(plans), id, to)
}

fn moves(expected: &[(&str, usize)]) -> Vec<(String, usize)> {
    expected
        .iter()
        .map(|(id, at)| ((*id).to_owned(), *at))
        .collect()
}

#[test]
fn moves_what_waits_among_what_waits_and_starts_a_plan_put_there_or_at_the_head_of_the_plans() {
    assert_eq!(moved(&["a", "b"], &["p", "q"], "b", 0.), moves(&[("b", 0)]));
    assert_eq!(moved(&["a", "b"], &["p", "q"], "q", 0.), moves(&[("q", 0)]));
    assert_eq!(moved(&["a", "b"], &["p", "q"], "q", 2.), moves(&[("q", 2)]));
    // Further down among the plans, nothing: they stand by when they start.
    assert_eq!(moved(&["a", "b"], &["p", "q"], "p", 3.), moves(&[]));
}

#[test]
fn starts_the_plans_a_row_is_put_below_top_down_each_ahead_of_it_after_it_goes_to_the_back_of_what_waits()
 {
    // What continues, below a plan that hasn't started: the plan starts ahead of it.
    assert_eq!(moved(&["a"], &["p"], "a", 1.), moves(&[("a", 0), ("p", 0)]));
    // Between two plans: the first starts, the second stays a plan.
    assert_eq!(
        moved(&["a", "b"], &["p", "q"], "a", 2.),
        moves(&[("a", 1), ("p", 1)])
    );
    assert_eq!(
        moved(&["a", "b"], &["p", "q"], "a", 3.),
        moves(&[("a", 1), ("p", 1), ("q", 2)])
    );
}

#[test]
fn remembers_what_moved_in_across_a_reload_or_restart_and_every_task_it_has_drawn_however_many_there_are()
 {
    let arrived = Arrived::new(Saved::in_memory());
    // Drawn outside Settled, then in it: this window watched it settle, so it moves in, once.
    arrived.watch(&["t6".to_owned()]);
    assert!(!arrived.arrives_quietly("t6"));
    arrived.mark_arrived(&["t6".to_owned()]);
    assert!(arrived.arrives_quietly("t6"));
    // What settled before this window looked is drawn there as it is.
    assert!(arrived.arrives_quietly("t7"));
    // A window reloaded: the task is at work when it is first drawn, and settles again.
    arrived.forget();
    arrived.watch(&["t6".to_owned()]);
    assert!(arrived.arrives_quietly("t6"));
    // Thousands of settled tasks later, the first is still known.
    let many: Vec<String> = (0..5000).map(|i| format!("many{i}")).collect();
    arrived.mark_arrived(&many);
    assert!(arrived.has_arrived("t6"));
    assert!(arrived.has_arrived("many0"));
    arrived.forget();
    assert!(arrived.has_arrived("t6"));
    assert!(arrived.has_arrived("many4999"));
}

fn task_ids(tasks: &[Task]) -> Vec<String> {
    tasks.iter().map(|work| work.task_id.clone()).collect()
}

fn names(expected: &[&str]) -> Vec<String> {
    expected.iter().map(|id| (*id).to_owned()).collect()
}

fn lanes_of_tasks(tasks: Vec<althar_contract::BoardTask>) -> Lanes {
    lanes(&board_of(tasks, Vec::new()))
}

fn stopped_task(task_id: &str, by: serde_json::Value) -> althar_contract::BoardTask {
    task(json!({
        "taskId": task_id, "threadId": format!("th-{task_id}"), "title": format!("Stopped {task_id}"),
        "phase": "stopped", "startedAt": "2026-09-30T13:00:00.000Z",
        "stopped": { "by": by, "at": "2026-09-30T14:00:00.000Z" },
    }))
}

fn at_work() -> althar_contract::BoardTask {
    task(json!({
        "taskId": "w", "title": "At work", "phase": "running", "step": "implement",
        "startedAt": "2026-10-01T09:00:00.000Z",
    }))
}

#[test]
fn is_held_up_next_outside_needs_you_and_running_counts_only_work_an_agent_is_on() {
    let lanes = lanes_of_tasks(vec![
        at_work(),
        stopped_task("d", json!("declined")),
        stopped_task("i", json!("interrupted")),
        stopped_task("n", serde_json::Value::Null),
    ]);
    assert_eq!(task_ids(&lanes.running), names(&["w"]));
    assert_eq!(lanes.at_work, 1);
    let mut stopped = task_ids(&lanes.stopped);
    stopped.sort();
    assert_eq!(stopped, names(&["d", "i", "n"]));
    assert_eq!(yours_of(&lanes), 0);
    assert_eq!(lanes.up_next, 3);
}

fn waiting(task_id: &str, place: i64, with: serde_json::Value) -> althar_contract::BoardTask {
    let mut merged = json!({
        "taskId": task_id, "threadId": format!("th-{task_id}"), "title": format!("Waiting {task_id}"),
        "phase": "running", "queued": { "busy": 4, "atOnce": 4 }, "inLine": true, "place": place,
    });
    if let (Some(base), Some(with)) = (merged.as_object_mut(), with.as_object()) {
        base.extend(with.clone());
    }
    task(merged)
}

fn planned() -> althar_contract::BoardTask {
    task(json!({
        "taskId": "p", "title": "Add a retry", "phase": "planned",
        "plan": {
            "id": "pln1", "steps": [], "startsAt": "2026-10-01T10:00:20.000Z", "reason": "It knows the code.",
            "end": null,
        },
    }))
}

fn held() -> althar_contract::BoardTask {
    task(json!({
        "taskId": "h", "title": "Hold off", "phase": "held",
        "plan": { "id": "pln1", "steps": [], "startsAt": null, "reason": "It knows the code.", "end": null },
    }))
}

#[test]
fn goes_up_next_when_no_agent_has_worked_on_it_in_the_order_its_line_starts_above_planned_and_held_plans()
 {
    let lanes = lanes_of_tasks(vec![
        held(),
        planned(),
        waiting("b", 2, json!({})),
        waiting("a", 1, json!({})),
        waiting("c", 3, json!({})),
    ]);
    assert_eq!(task_ids(&lanes.next), names(&["a", "b", "c", "p", "h"]));
    assert_eq!(lanes.free, 3);
    assert!(lanes.running.is_empty());
}

#[test]
fn goes_up_next_when_it_is_a_that_no_agent_has_worked_on_yet() {
    // Whatever its kind: a change with a plan, a quick task, a review of someone else's pull request, a prototype.
    for with in [
        json!({ "kind": "change", "planWaits": true }),
        json!({ "kind": "plain", "planWaits": true }),
        json!({ "kind": "review", "plan": null, "step": null }),
        json!({ "kind": "plain", "title": "Prototype the board", "planWaits": true }),
    ] {
        let lanes = lanes_of_tasks(vec![waiting("a", 1, with)]);
        assert_eq!(task_ids(&lanes.next), names(&["a"]));
        assert_eq!(lanes.free, 1);
        assert!(lanes.running.is_empty());
    }
}

#[test]
fn stays_running_when_an_agent_of_it_is_at_work_and_another_turn_of_it_waits_for_a_place() {
    let mid_work = task(json!({
        "taskId": "m", "phase": "running", "step": "implement", "queued": { "busy": 4, "atOnce": 4 },
    }));
    let lanes = lanes_of_tasks(vec![mid_work, waiting("a", 1, json!({}))]);
    assert_eq!(task_ids(&lanes.next), names(&["a"]));
    assert_eq!(task_ids(&lanes.running), names(&["m"]));
    assert_eq!(lanes.at_work, 1);
}

fn continuing(task_id: &str, place: i64, with: serde_json::Value) -> althar_contract::BoardTask {
    let mut merged = json!({
        "taskId": task_id, "threadId": format!("th-{task_id}"), "title": format!("Going on {task_id}"),
        "phase": "running", "step": "implement", "queued": { "busy": 4, "atOnce": 4 }, "continues": true,
        "place": place,
    });
    if let (Some(base), Some(with)) = (merged.as_object_mut(), with.as_object()) {
        base.extend(with.clone());
    }
    task(merged)
}

fn offline() -> althar_contract::BoardTask {
    task(json!({
        "taskId": "z", "threadId": "th-z", "title": "Offline z", "phase": "running", "step": "review",
        "queued": null, "continues": true,
        "reconnects": { "agentId": "claude-code", "service": "Claude", "offline": true, "next": null, "failure": null },
    }))
}

#[test]
fn continues_up_next_ahead_of_the_line_then_plans_then_what_is_paused_running_counts_only_work_at_it()
 {
    let lanes = lanes_of_tasks(vec![
        at_work(),
        waiting("b", 4, json!({})),
        offline(),
        continuing("y", 2, json!({})),
        waiting("a", 3, json!({})),
        continuing("x", 1, json!({})),
        planned(),
    ]);
    assert_eq!(
        task_ids(&lanes.next),
        names(&["x", "y", "a", "b", "p", "z"])
    );
    assert_eq!(
        (lanes.continuing, lanes.free, lanes.paused, lanes.up_next),
        (2, 2, 1, 6)
    );
    assert_eq!(task_ids(&lanes.running), names(&["w"]));
    assert_eq!(lanes.at_work, 1);
}

#[test]
fn says_after_which_task_one_waiting_for_the_checkout_starts_and_that_it_works_local_adr_091() {
    let local = task(json!({
        "taskId": "l", "threadId": "th-l", "kind": "change", "title": "Fix the login", "phase": "running",
        "step": "implement", "queued": null, "continues": true, "local": true,
        "waitsForCheckout": { "why": "taken", "by": { "taskId": "w", "title": "Dark mode for Settings" } },
    }));
    let lanes = lanes_of_tasks(vec![at_work(), local]);
    assert_eq!(task_ids(&lanes.next), names(&["l"]));
    // Nothing of it has begun, so it doesn't continue; it waits at the end of Up next, under a divider of its own.
    assert_eq!(lanes.paused, 1);
    assert_eq!(lanes.continuing, 0);
}

#[test]
fn moves_to_running_by_itself_once_an_agent_frees_and_it_starts() {
    let lanes = lanes_of_tasks(vec![waiting(
        "a",
        1,
        json!({ "inLine": null, "queued": null, "step": "implement" }),
    )]);
    assert!(lanes.next.is_empty());
    assert_eq!(task_ids(&lanes.running), names(&["a"]));
}

#[test]
fn puts_the_line_in_its_places_those_the_runtime_gave_no_place_after_oldest_first() {
    let in_line = |task_id: &str, place: Option<i64>, created_at: &str| {
        let mut merged = json!({
            "taskId": task_id, "title": format!("In line {task_id}"), "phase": "running",
            "queued": { "busy": 4, "atOnce": 4 }, "inLine": true, "createdAt": created_at,
        });
        if let (Some(place), Some(base)) = (place, merged.as_object_mut()) {
            base.insert("place".to_owned(), json!(place));
        }
        task(merged)
    };
    let lanes = lanes_of_tasks(vec![
        in_line("late", None, "2026-10-01T09:20:00.000Z"),
        in_line("early", None, "2026-10-01T09:10:00.000Z"),
        in_line("second", Some(2), "2026-10-01T09:30:00.000Z"),
        in_line("first", Some(1), "2026-10-01T09:40:00.000Z"),
    ]);
    assert_eq!(
        task_ids(&lanes.next),
        names(&["first", "second", "early", "late"])
    );
}

#[test]
fn stays_under_way_before_its_call_is_read_never_in_needs_you_for_a_moment_dev_173() {
    let lanes = lanes(&board_of(
        vec![task(json!({
            "taskId": "t3", "threadId": "th3", "title": "Ship it", "phase": "waiting",
            "createdAt": "2026-10-01T08:00:00.000Z",
        }))],
        vec![board_fixtures::call(json!({
            "id": "a2", "taskId": null, "threadId": "thc", "title": "Run make clean", "command": "make clean",
            "taskTitle": null,
        }))],
    ));
    assert_eq!(task_ids(&lanes.running), names(&["t3"]));
    assert!(lanes.waiting.is_empty());
    assert_eq!(lanes.calls.len(), 1);
}

#[test]
fn lists_scratch_by_each_chats_latest_exchange_and_clears_one_by_settling_it() {
    let said = |at: &str, text: &str, by: &str| json!({ "at": at, "by": by, "said": text });
    let older = task(json!({
        "taskId": "t9", "threadId": "th9", "title": "How does retry work?", "phase": "ready", "scratch": true,
        "latest": said("2026-10-01T09:00:00.000Z", "It doubles the wait each time.", "lead"),
    }));
    let newer = task(json!({
        "taskId": "t10", "threadId": "th10", "title": "Which lane heights?", "phase": "ready", "scratch": true,
        "createdAt": "2026-09-01T09:00:00.000Z",
        "latest": said("2026-10-01T09:50:00.000Z", "Try 52 and 64.", "person"),
    }));
    let lanes = lanes_of_tasks(vec![older, newer]);
    assert_eq!(task_ids(&lanes.scratch), names(&["t10", "t9"]));
}

#[test]
fn shows_what_was_kept_for_later_without_when_done_only_where_it_can_be_and_why_done_failed_and_settled_again_on_a_press()
 {
    let kept = |task_id: &str, with: serde_json::Value| {
        let mut merged = json!({
            "taskId": task_id, "threadId": format!("th-{task_id}"), "title": format!("Kept {task_id}"),
            "phase": "kept", "kind": "plain", "branch": null,
        });
        if let (Some(base), Some(with)) = (merged.as_object_mut(), with.as_object()) {
            base.extend(with.clone());
        }
        task(merged)
    };
    let settled = |task_id: &str, at: serde_json::Value| {
        task(json!({
            "taskId": task_id, "threadId": format!("th-{task_id}"), "phase": "settled", "state": "done", "settledAt": at,
        }))
    };
    let mut snapshot = board_of(
        vec![
            kept("k1", json!({ "keptAt": null })),
            kept("k2", json!({ "keptAt": "2026-10-01T09:00:00.000Z" })),
            kept(
                "k3",
                json!({ "kind": "review", "keptAt": "2026-10-01T08:00:00.000Z" }),
            ),
            kept("k4", json!({ "keptAt": null })),
            settled("s1", json!("2026-10-01T10:00:00.000Z")),
            settled("s2", serde_json::Value::Null),
            settled("s3", serde_json::Value::Null),
        ],
        Vec::new(),
    );
    snapshot.settled_total = 3.0.into();
    let lanes = lanes(&snapshot);
    // The latest kept first, and settled, those at no known time last.
    assert_eq!(task_ids(&lanes.kept), names(&["k2", "k3", "k1", "k4"]));
    assert_eq!(task_ids(&lanes.settled), names(&["s1", "s2", "s3"]));
}

#[test]
fn draws_plans_waiting_stopped_and_planless_work_stuck_calls_and_what_settled() {
    let plan_at = |starts_at: serde_json::Value| json!({ "id": "pln1", "steps": [], "startsAt": starts_at, "reason": "It knows the code.", "end": null });
    let settled = |task_id: &str, at: serde_json::Value| {
        task(json!({
            "taskId": task_id, "phase": "settled", "state": "done", "settledAt": at, "branch": null,
        }))
    };
    let lanes = lanes_of_tasks(vec![
        task(
            json!({ "taskId": "a", "title": "Held plan", "phase": "held", "plan": plan_at(serde_json::Value::Null) }),
        ),
        task(json!({
            "taskId": "b", "title": "Starting plan", "phase": "planned", "plan": plan_at(json!("2026-10-01T09:59:59.000Z")),
        })),
        task(json!({
            "taskId": "c", "title": "Counting down", "phase": "planned", "plan": plan_at(json!("2026-10-01T10:00:20.000Z")),
        })),
        task(json!({
            "taskId": "g", "phase": "settled", "state": "done", "settledAt": "2026-10-01T09:00:00.000Z",
        })),
        task(json!({
            "taskId": "h", "phase": "settled", "state": "done", "settledAt": "2026-10-01T09:30:00.000Z",
        })),
        settled("i", serde_json::Value::Null),
    ]);
    assert_eq!(task_ids(&lanes.next), names(&["b", "c", "a"]));
    assert_eq!(task_ids(&lanes.settled), names(&["h", "g", "i"]));
}

#[test]
fn says_a_task_whose_folder_is_being_set_up_before_its_lead_starts_is_under_way_and_why_no_step_has_begun()
 {
    let lanes = lanes_of_tasks(vec![
        task(
            json!({ "taskId": "s1", "title": "Installing", "phase": "running", "step": "implement", "settingUp": "install" }),
        ),
        task(
            json!({ "taskId": "s2", "title": "Its own setup", "phase": "running", "step": "implement", "settingUp": "kept" }),
        ),
    ]);
    assert_eq!(task_ids(&lanes.running), names(&["s1", "s2"]));
    assert!(lanes.stopped.is_empty());
}

#[test]
fn moves_in_when_this_window_watched_it_settle_and_is_drawn_there_as_it_is_after_a_lane_change_back_and_forth()
 {
    let arrived = Arrived::new(Saved::in_memory());
    let t6 = ["t6".to_owned()];
    // Drawn outside Settled, then in it: this window watched it settle.
    arrived.watch(&t6);
    assert!(!arrived.arrives_quietly("t6"));
    arrived.mark_arrived(&t6);
    // Its lead works on it again, and it settles again: it is in Settled as before.
    arrived.watch(&t6);
    assert!(arrived.arrives_quietly("t6"));
}

#[test]
fn draws_what_settled_before_this_window_looked_as_it_is_first_drawn_or_brought_by_a_later_snapshot()
 {
    let arrived = Arrived::new(Saved::in_memory());
    // No history kept, and a snapshot brings a task settled long ago: it doesn't move in.
    assert!(arrived.arrives_quietly("t6"));
    assert!(arrived.arrives_quietly("t7"));
}
