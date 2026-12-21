//! What the home says waits on the person (`features/home/needs.tsx` and `glance.ts`; the renderer's
//! `homeNeeds.test.tsx`, its cases of what a line says: the line as it is drawn is the view's).
#![cfg(feature = "wip-home")]

mod board_fixtures;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use althar_contract::{ProjectInk, ProjectSummary};
use althar_window::data::boards::{HomeAsked, HomeWork};
use althar_window::features::home::glance::{Glancing, HomeCards, home_glance_of, ref_of};
use althar_window::features::home::needs::{
    Answer, AnsweredCall, Need, ProjectRef, Saying, Waits, brief_of, needs_of,
};
use althar_window::shared::calls::{Glance, Reply};
use althar_window::shared::tasks::standing::NextThing;
use board_fixtures::{change_json, decoded, over, task_json};
use jiff::Timestamp;
use serde_json::{Value, json};

/// The kit's `commandGlance`, as far as these cases need it: a statement a line, two shown, the rest in a summary.
fn glance(command: &str) -> Glance {
    let statements = command
        .split(['\n', ';'])
        .flat_map(|part| part.split("&&"))
        .filter(|part| !part.trim().is_empty())
        .count();
    Glance {
        lines: statements.min(2),
        has_summary: statements > 2 || command.split('\n').count() > 3,
    }
}

fn task(with: Value) -> HomeWork {
    HomeWork {
        project_id: "p1".to_owned(),
        task: Arc::new(decoded(over(
            task_json(json!({ "phase": "ready", "createdAt": "2026-10-07T09:00:00.000Z" })),
            with,
        ))),
    }
}

fn call(id: &str, created_at: &str, with: Value) -> HomeAsked {
    let project_id = with
        .get("projectId")
        .and_then(Value::as_str)
        .unwrap_or("p1")
        .to_owned();
    HomeAsked {
        project_id,
        call: decoded(over(
            json!({
                "id": id, "kind": "permission", "title": format!("Run {id}"),
                "reason": "Deploying or publishing always asks.", "command": format!("make {id}"), "stuck": null,
                "createdAt": created_at, "taskId": format!("t-{id}"), "threadId": format!("th-{id}"),
                "taskTitle": "Ship it", "taskSlug": "ship-it",
            }),
            with,
        )),
    }
}

fn project() -> ProjectSummary {
    decoded(json!({
        "id": "p1", "name": "kestrel", "slug": "kestrel", "ink": "teal", "lastWorkAt": "2026-10-05T09:00:00.000Z",
        "repository": "/code/kestrel", "repositories": ["kestrel"], "worktrees": "/Users/me/Althar/kestrel",
        "tasks": 1, "running": 1, "yours": 0, "working": 1, "usageLimit": "move", "rotateAccounts": true,
        "onlyAccounts": null,
    }))
}

fn refs() -> HashMap<String, ProjectRef> {
    HashMap::from([("p1".to_owned(), ref_of(&project()))])
}

fn needs(waits: &Waits<'_>) -> Vec<Need> {
    let refs = refs();
    needs_of(
        waits,
        &Saying {
            refs: &refs,
            agent_name: &|_| String::new(),
            model_name: &|_, _| String::new(),
            glance: &glance,
            now: Timestamp::UNIX_EPOCH,
        },
    )
}

fn brief(with: Value) -> Option<String> {
    brief_of(&task(with).task)
}

#[test]
fn says_its_commits_in_no_pull_request_one_or_more() {
    let merged = change_json(json!({ "state": "merged" }));
    assert_eq!(
        brief(json!({ "change": merged, "unshipped": { "commits": 1, "add": 5, "del": 1 } }))
            .as_deref(),
        Some("1 commit in no pull request · +5 −1")
    );
    assert_eq!(
        brief(json!({ "change": merged, "unshipped": { "commits": 3, "add": 9, "del": 2 } }))
            .as_deref(),
        Some("3 commits in no pull request · +9 −2")
    );
}

#[test]
fn says_what_waits_for_ship_by_the_pull_request_it_goes_to_and_offers_ship() {
    let held = json!({ "since": "2026-10-01T10:00:00.000Z", "commits": 2 });
    assert_eq!(
        brief(json!({ "change": change_json(json!({ "draft": false })), "held": held })).as_deref(),
        Some("api #12 · 2 commits not shipped")
    );
    assert_eq!(
        brief(json!({
            "change": change_json(json!({ "state": "merged" })),
            "held": { "since": "2026-10-01T10:00:00.000Z", "commits": 1 },
        }))
        .as_deref(),
        Some("1 commit not shipped")
    );
}

#[test]
fn says_nothing_changed_on_a_branch_with_no_files_and_only_which_pull_request_one_merged_or_closed_was()
 {
    assert_eq!(
        brief(json!({ "changed": { "files": 0, "add": 0, "del": 0 } })).as_deref(),
        Some("Nothing changed on its branch")
    );
    assert_eq!(
        brief(json!({ "change": change_json(json!({ "state": "closed" })) })).as_deref(),
        Some("api #12")
    );
}

#[test]
fn says_how_many_findings_a_review_drafted_none_or_one() {
    let reviewing = json!({
        "product": "github", "repository": "kestrel/api", "number": 1199,
        "url": "https://github.com/kestrel/api/pull/1199", "title": "Retry webhooks", "author": "ninemate",
        "outside": true, "additions": 1, "deletions": 0, "findings": 0, "blocking": 0, "verdict": null,
        "posted": null,
    });
    assert_eq!(
        brief(json!({ "kind": "review", "reviewing": reviewing })).as_deref(),
        Some("api #1199 · by ninemate · no findings")
    );
    assert_eq!(
        brief(json!({ "kind": "review", "reviewing": over(reviewing, json!({ "findings": 1 })) }))
            .as_deref(),
        Some("api #1199 · by ninemate · 1 finding")
    );
}

#[test]
fn says_why_a_conflict_wasnt_asked_of_its_lead_beside_its_button() {
    let why = "“Resolve conflicts automatically” is off for this task.";
    let ready = [task(json!({
        "kind": "change", "change": change_json(json!({ "conflicts": true })), "conflictUnsent": why,
    }))];
    let all = needs(&Waits {
        ready: &ready,
        ..Default::default()
    });
    assert_eq!(all[0].brief, Some(format!("api #12 · {why}")));
    assert!(all[0].ready.is_some());
}

#[test]
fn says_why_a_change_whose_last_work_is_still_on_its_worker_isnt_ready_with_no_merge_or_ship_beside_it()
 {
    let why = "hermes-box isn’t connected, so the task’s last work there hasn’t come home. Ship and Merge wait for it.";
    let passed = change_json(json!({
        "draft": false,
        "checks": { "outcome": "passed", "passed": 1, "failed": 0, "running": 0, "total": 1, "failing": [], "list": [] },
    }));
    let held = json!({ "since": "2026-10-07T09:00:00.000Z", "commits": 2 });
    let ready = [
        task(json!({ "kind": "change", "change": passed })),
        task(json!({ "taskId": "t2", "kind": "change", "change": passed, "held": held })),
    ];
    let all = needs(&Waits {
        ready: &ready,
        ..Default::default()
    });
    let next = |need: &Need| need.ready.as_ref().map(|(_, next)| next.clone());
    assert_eq!(next(&all[0]), Some(NextThing::Merge));
    assert_eq!(next(&all[1]), Some(NextThing::Ship { commits: 2. }));
    let ready = [
        task(json!({ "kind": "change", "change": passed, "notInWorkspace": why })),
        task(
            json!({ "taskId": "t2", "kind": "change", "change": passed, "held": held, "notInWorkspace": why }),
        ),
    ];
    let waits = needs(&Waits {
        ready: &ready,
        ..Default::default()
    });
    for need in &waits {
        assert_eq!(need.kind, "Not ready to accept");
        assert_eq!(need.brief.as_deref(), Some(why));
        assert!(need.ready.is_none());
    }
    assert_eq!(waits.len(), 2);
}

fn allowed(call: HomeAsked) -> AnsweredCall {
    AnsweredCall {
        call,
        reply: Reply {
            allow: true,
            reason: None,
            always: None,
        },
    }
}

#[test]
fn stay_where_they_came_among_those_still_listed_before_one_at_the_same_time_by_id_or_last_after_all_of_them()
 {
    let listed = [
        call("b", "2026-10-07T09:10:00.000Z", json!({})),
        call("d", "2026-10-07T09:20:00.000Z", json!({})),
    ];
    let answered = [
        allowed(call("a", "2026-10-07T09:10:00.000Z", json!({}))),
        allowed(call("c", "2026-10-07T09:15:00.000Z", json!({}))),
        allowed(call("e", "2026-10-07T09:30:00.000Z", json!({}))),
    ];
    let all = needs(&Waits {
        calls: &listed,
        answered: &answered,
        ..Default::default()
    });
    let ids: Vec<&str> = all.iter().map(|need| need.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "d", "e"]);
}

#[test]
fn say_a_never_was_kept_in_the_projects_rules_with_what_it_asks_said_once_where_it_is_its_command()
{
    let asked = call(
        "x",
        "2026-10-07T09:10:00.000Z",
        json!({ "title": "make clean", "command": "make clean" }),
    );
    let answered = [AnsweredCall {
        call: asked,
        reply: Reply {
            allow: false,
            reason: None,
            always: Some(decoded(json!("exact"))),
        },
    }];
    let all = needs(&Waits {
        answered: &answered,
        ..Default::default()
    });
    assert_eq!(
        all[0].answer,
        Some(Answer {
            kind: "Denied".to_owned(),
            said: "Never".to_owned(),
            note: "kept in kestrel’s rules".to_owned(),
            denied: true,
        })
    );
    // What it asks is said once: its title is its command, so no command under it.
    assert_eq!(all[0].title, "make clean");
    assert_eq!(all[0].command, None);
}

fn stuck(why: &str) -> HomeAsked {
    call(
        "s",
        "2026-10-07T09:10:00.000Z",
        json!({
            "kind": "stuck",
            "stuck": { "step": "implement", "why": why, "detail": null, "agentId": "claude-code", "round": 0, "open": 0 },
        }),
    )
}

#[test]
fn signs_its_agent_in_again_where_it_is_signed_out_as_its_tasks_card_does_first() {
    let calls = [stuck("signed_out")];
    let all = needs(&Waits {
        calls: &calls,
        ..Default::default()
    });
    assert_eq!(all[0].sign_in.as_deref(), Some("claude-code"));
}

#[test]
fn opens_its_task_for_any_other_reason_or_where_the_place_cant_sign_in() {
    let calls = [stuck("stalled")];
    let all = needs(&Waits {
        calls: &calls,
        ..Default::default()
    });
    assert_eq!(all[0].sign_in, None);
    assert!(all[0].permission.is_none());
}

#[test]
fn waits_on_the_person_among_the_projects_calls_under_the_computers_name_where_the_home_keeps_such_chats()
 {
    let place = ProjectRef {
        seed: "proj_here".to_owned(),
        ink: ProjectInk::Slate,
        name: "This Mac".to_owned(),
    };
    let asked = HomeCards {
        projects: vec![project()],
        tasks: vec![],
        calls: vec![call(
            "a",
            "2026-10-07T09:10:00.000Z",
            json!({ "projectId": "proj_here" }),
        )],
    };
    let none = HashMap::new();
    let saying = Saying {
        refs: &none,
        agent_name: &|_| String::new(),
        model_name: &|_, _| String::new(),
        glance: &glance,
        now: Timestamp::UNIX_EPOCH,
    };
    let (merging, here) = (HashSet::new(), HashSet::new());
    let glancing = |places| Glancing {
        answered: &[],
        merging: &merging,
        merged_here: &here,
        places,
    };
    assert!(
        home_glance_of(Some(&asked), &glancing(&none), &saying)
            .needs
            .is_empty()
    );
    let places = HashMap::from([("proj_here".to_owned(), place.clone())]);
    let needs = home_glance_of(Some(&asked), &glancing(&places), &saying).needs;
    assert_eq!(needs[0].id, "a");
    assert_eq!(needs[0].project, place);
}
