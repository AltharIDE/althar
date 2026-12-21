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
