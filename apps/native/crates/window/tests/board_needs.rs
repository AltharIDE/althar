//! What waits on the person in a project, as the bar's count previews it (`features/board/needs.ts`; the renderer's
//! `board.test.tsx` and `boardCards.test.tsx`, their cases of what it lists).
#![cfg(feature = "wip-board")]

mod board_fixtures;

use std::collections::HashSet;

use althar_contract::{BoardCall, BoardSnapshot, BoardTask};
use althar_window::features::board::lanes::{Lanes, lanes_of, yours_of};
use althar_window::features::board::needs::{WorkNeed, first_need_of, needs_of};
use board_fixtures::{board, board_of, call as call_of, change_json, decoded, permission, task};
use serde_json::{Value, json};

const NOW: &str = "2026-10-01T10:00:00.000Z";

fn lanes(board: &BoardSnapshot) -> Lanes {
    lanes_of(board, &HashSet::new(), &HashSet::new())
}

fn needs(lanes: &Lanes, here: Option<&str>) -> Vec<WorkNeed> {
    needs_of(lanes, &|_| String::new(), here, NOW)
}

fn kinds(needs: &[WorkNeed]) -> Vec<(&str, &str)> {
    needs
        .iter()
        .map(|need| (need.kind.as_str(), need.title.as_str()))
        .collect()
}

fn board_without_calls(tasks: Vec<BoardTask>) -> BoardSnapshot {
    board_of(tasks, Vec::new())
}

fn call(with: Value) -> BoardCall {
    call_of(with)
}

#[test]
fn keeps_a_call_its_own_card_where_no_task_on_the_board_waits_on_it_and_a_waiting_task_whose_call_isnt_read_yet_under_way()
 {
    let question = call(
        json!({ "id": "q1", "kind": "question", "taskId": null, "taskTitle": null, "threadId": "thc" }),
    );
    let held = call(json!({ "id": "a2", "taskId": "t1", "threadId": "th1" }));
    let lanes = lanes(&board_of(
        vec![
            task(json!({ "taskId": "t1", "threadId": "th1", "phase": "held" })),
            task(
                json!({ "taskId": "t9", "threadId": "th9", "title": "Asks soon", "phase": "waiting" }),
            ),
        ],
        vec![question, held],
    ));
    assert_eq!(
        lanes
            .calls
            .iter()
            .map(|call| call.id.as_str())
            .collect::<Vec<_>>(),
        ["q1", "a2"]
    );
    assert!(lanes.waiting.is_empty());
    assert_eq!(
        lanes
            .running
            .iter()
            .map(|work| work.task_id.as_str())
            .collect::<Vec<_>>(),
        ["t9"]
    );
    assert_eq!(
        kinds(&needs(&lanes, None)),
        [
            ("Question", "Run make deploy"),
            ("Permission", "Run make deploy")
        ]
    );
    assert_eq!(yours_of(&lanes), 2);
}

#[test]
fn keeps_a_plain_task_that_finished_in_needs_you_counted_until_the_person_keeps_it_for_later_the_latest_kept_first()
 {
    let finished = task(json!({
        "taskId": "p1", "threadId": "thp1", "title": "Which partners call v1?", "phase": "ready", "kind": "plain",
        "branch": null,
    }));
    let ready = task(json!({
        "taskId": "t4", "threadId": "th4", "title": "Rate-limit refunds", "phase": "ready", "change": change_json(json!({})),
    }));
    let lanes_now = lanes(&board_without_calls(vec![finished.clone(), ready.clone()]));
    let ids = |tasks: &[std::sync::Arc<BoardTask>]| -> Vec<String> {
        tasks.iter().map(|work| work.task_id.clone()).collect()
    };
    assert_eq!(ids(&lanes_now.ready), ["p1", "t4"]);
    assert!(lanes_now.kept.is_empty());
    assert_eq!(yours_of(&lanes_now), 2);
    assert_eq!(
        kinds(&needs(&lanes_now, None)),
        [
            ("Finished", "Which partners call v1?"),
            // In its card's word: a check of its failed.
            ("Not ready to accept", "Rate-limit refunds"),
        ]
    );
    assert_eq!(first_need_of(&lanes_now, None).as_deref(), Some("thp1"));
    // Kept for later, it is out of Needs you, with what else was kept, the latest first.
    let older = task(json!({
        "taskId": "p2", "threadId": "thp2", "title": "Prototype the tabs", "phase": "kept", "kind": "plain",
        "keptAt": "2026-10-01T09:00:00.000Z",
    }));
    let mut kept_one = finished;
    kept_one = decoded({
        let mut value = serde_json::to_value(&kept_one).unwrap_or_default();
        value["phase"] = json!("kept");
        value["keptAt"] = json!("2026-10-02T09:00:00.000Z");
        value
    });
    let kept = lanes(&board_without_calls(vec![older, kept_one, ready]));
    assert_eq!(ids(&kept.ready), ["t4"]);
    assert_eq!(ids(&kept.kept), ["p1", "p2"]);
    assert_eq!(yours_of(&kept), 1);
    assert_eq!(first_need_of(&kept, None).as_deref(), Some("th4"));
}

#[test]
fn keeps_a_merged_task_with_commits_after_its_pull_request_in_needs_you_and_settles_it_once_they_are_left_out()
 {
    let after = task(json!({
        "taskId": "t8", "threadId": "th8", "title": "Cap parallel agents per machine", "state": "done", "phase": "ready",
        "change": change_json(json!({ "state": "merged" })),
        "unshipped": { "commits": 1, "add": 300, "del": 304 }, "settledAt": "2026-10-01T09:30:00.000Z",
    }));
    let before = lanes(&board_without_calls(vec![after]));
    assert_eq!(
        before
            .ready
            .iter()
            .map(|work| work.task_id.as_str())
            .collect::<Vec<_>>(),
        ["t8"]
    );
    assert_eq!(yours_of(&before), 1);
    assert_eq!(
        needs(&before, None)
            .iter()
            .map(|need| need.title.as_str())
            .collect::<Vec<_>>(),
        ["Cap parallel agents per machine"]
    );
}

#[test]
fn lists_a_drafted_review_as_one_to_post_by_its_pull_request_and_whose_it_is() {
    let reviewing = json!({
        "product": "github", "repository": "kestrel/api", "number": 1199, "url": "https://github.com/kestrel/api/pull/1199",
        "title": "Retry webhooks", "author": "ninemate", "outside": true, "additions": 12, "deletions": 3, "findings": 3,
        "blocking": 1, "verdict": "changes", "posted": null,
    });
    let lanes = lanes(&board_without_calls(vec![task(json!({
        "taskId": "r1", "threadId": "thr1", "title": "Review #1199", "phase": "ready", "kind": "review",
        "reviewing": reviewing, "branch": null,
    }))]));
    let listed = needs(&lanes, None);
    assert_eq!(
        listed
            .iter()
            .map(|need| (
                need.kind.as_str(),
                need.title.as_str(),
                need.meta.as_deref()
            ))
            .collect::<Vec<_>>(),
        [(
            "Review drafted",
            "Review #1199",
            Some("PR #1199 by ninemate")
        )]
    );
    assert_eq!(yours_of(&lanes), 1);
}

#[test]
fn lists_what_needs_the_person_the_task_on_screen_among_them_but_opening_nothing_and_opens_the_first_of_the_others()
 {
    let lanes_now = lanes(&board());
    let listed = needs(&lanes_now, Some("th3"));
    assert_eq!(
        listed
            .iter()
            .map(|need| (need.kind.as_str(), need.title.as_str(), need.here))
            .collect::<Vec<_>>(),
        [
            ("Permission", "Run make deploy", true),
            ("Ready to accept", "Rate-limit refunds", false),
            ("Ready to accept", "Tidy the docs", false),
        ]
    );
    // Each opens its task.
    assert_eq!(
        listed
            .iter()
            .map(|need| need.thread_id.as_str())
            .collect::<Vec<_>>(),
        ["th3", "th4", "th5"]
    );
    assert_eq!(first_need_of(&lanes_now, None).as_deref(), Some("th3"));
    assert_eq!(
        first_need_of(&lanes_now, Some("th3")).as_deref(),
        Some("th4")
    );
    let only_call = lanes(&board_of(Vec::new(), vec![permission()]));
    assert_eq!(first_need_of(&only_call, Some("th3")), None);
}

#[test]
fn lists_work_its_lead_couldnt_resolve_a_conflict_for_as_a_merge_conflict_with_why_among_what_needs_the_person()
 {
    let why = "The lead couldn’t resolve the conflict with main, in README.md. The merge of origin/main isn’t committed.";
    let lanes = lanes(&board_without_calls(vec![task(json!({
        "taskId": "t8", "threadId": "th8", "title": "Add a limit", "phase": "ready", "handedBack": why,
    }))]));
    assert_eq!(
        lanes
            .ready
            .iter()
            .map(|work| work.task_id.as_str())
            .collect::<Vec<_>>(),
        ["t8"]
    );
    // In its card's word, as every place says it.
    assert_eq!(
        needs(&lanes, None)
            .iter()
            .map(|need| (
                need.kind.as_str(),
                need.title.as_str(),
                need.meta.as_deref()
            ))
            .collect::<Vec<_>>(),
        [("Merge conflict", "Add a limit", Some(why))]
    );
}

#[test]
fn puts_a_task_that_waits_only_on_issues_its_lead_drafted_in_needs_you_counted_once_not_in_running()
{
    let lanes = lanes(&board_without_calls(vec![task(json!({
        "taskId": "t7", "threadId": "th7", "title": "File the gaps", "phase": "waiting",
        "issues": { "drafts": 2, "changes": 0 },
    }))]));
    assert_eq!(
        lanes
            .issues
            .iter()
            .map(|work| work.task_id.as_str())
            .collect::<Vec<_>>(),
        ["t7"]
    );
    assert_eq!(lanes.running.len(), 0);
    assert_eq!(yours_of(&lanes), 1);
    assert_eq!(
        kinds(&needs(&lanes, None)),
        [("Issues to file", "File the gaps")]
    );
}

#[test]
fn lists_work_whose_failing_checks_its_lead_brought_to_the_person_as_not_ready_to_accept_with_its_line()
 {
    let why = "Fails on main too: test times out in limit.test.ts.";
    let lanes = lanes(&board_without_calls(vec![task(json!({
        "taskId": "t9", "threadId": "th9", "title": "Add a limit", "phase": "ready", "change": change_json(json!({})),
        "checksBack": why,
    }))]));
    assert_eq!(
        needs(&lanes, None)
            .iter()
            .map(|need| (
                need.kind.as_str(),
                need.title.as_str(),
                need.meta.as_deref()
            ))
            .collect::<Vec<_>>(),
        [("Not ready to accept", "Add a limit", Some(why))]
    );
}

#[test]
fn says_what_stopped_a_step_publishing_or_with_no_agent_to_name_on_a_task_s_card_and_a_calls_own_listed_for_the_bar()
 {
    let stuck = |id: &str, step: &str, why: &str, task_id: Option<&str>| {
        call(json!({
            "id": id, "kind": "stuck", "title": "", "command": null, "taskId": task_id,
            "threadId": task_id.map_or("thc".to_owned(), |one| format!("th-{one}")),
            "stuck": { "step": step, "why": why, "detail": null, "agentId": null, "round": 0, "open": 0 },
        }))
    };
    // Listed for the bar as it is on the board.
    let lanes = lanes(&board_of(
        Vec::new(),
        vec![stuck("x3", "implement", "session_ended", None)],
    ));
    let listed = needs(&lanes, Some("thc"));
    assert_eq!(listed.len(), 1);
    assert!(listed[0].title.starts_with("The agent closed"));
    assert!(listed[0].here);
}

#[test]
fn names_the_task_on_screen_among_what_needs_you_waiting_on_its_call_or_ready() {
    let lanes = lanes(&board_of(
        vec![
            task(
                json!({ "taskId": "t3", "threadId": "th3", "title": "Ship it", "phase": "waiting" }),
            ),
            task(json!({
                "taskId": "t4", "threadId": "th4", "title": "Tidy the docs", "phase": "ready",
                "branch": "althar/tidy-the-docs",
            })),
        ],
        vec![permission()],
    ));
    assert_eq!(
        needs(&lanes, Some("th3"))
            .iter()
            .map(|need| (need.title.as_str(), need.here))
            .collect::<Vec<_>>(),
        [("Run make deploy", true), ("Tidy the docs", false)]
    );
    assert_eq!(
        needs(&lanes, Some("th4"))
            .iter()
            .map(|need| (need.title.as_str(), need.meta.as_deref(), need.here))
            .collect::<Vec<_>>(),
        [
            ("Run make deploy", Some("Ship it"), false),
            ("Tidy the docs", Some("althar/tidy-the-docs"), true),
        ]
    );
}
