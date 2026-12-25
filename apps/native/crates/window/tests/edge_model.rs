//! The edge's view model (`features/edge/useEdge.ts`; the renderer's `edge.test.tsx`, its cases of what is said as it
//! comes, what is answered there and what it reads: the sheet and the island as they are drawn are the view's).
mod board_fixtures;
mod support;

use std::collections::HashSet;
use std::sync::Arc;

use althar_contract::{ErrorCode, ErrorCodeNotFound, ProjectSummary};
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_window::data::boards::{HomeAsked, HomeWork};
use althar_window::features::edge::model::{EdgeModel, SAY_FOR, came_in, sayable};
use althar_window::features::home::glance::HomeCards;
use board_fixtures::{decoded, over, task_json};
use serde_json::{Value, json};
use support::{Opened, opened};

fn project(id: &str) -> Value {
    json!({
        "id": id, "name": "kestrel", "slug": "kestrel", "ink": "teal", "lastWorkAt": null, "repository": null,
        "repositories": [], "worktrees": null, "tasks": 1, "running": 1, "yours": 0, "working": 1,
        "usageLimit": "move", "rotateAccounts": true, "onlyAccounts": null,
    })
}

fn asked(id: &str, kind: &str) -> HomeAsked {
    HomeAsked {
        project_id: "p1".to_owned(),
        call: decoded(json!({
            "id": id, "kind": kind, "title": "Run make", "reason": "", "command": "make", "stuck": null,
            "createdAt": "2026-10-07T09:00:00.000Z", "taskId": format!("t-{id}"), "threadId": format!("th-{id}"),
            "taskTitle": "Ship it", "taskSlug": "ship-it",
        })),
    }
}

fn work(id: &str, with: Value) -> HomeWork {
    HomeWork {
        project_id: "p1".to_owned(),
        task: Arc::new(decoded(over(
            task_json(json!({ "taskId": id, "threadId": format!("th-{id}"), "phase": "ready" })),
            with,
        ))),
    }
}

fn home(calls: Vec<HomeAsked>, tasks: Vec<HomeWork>) -> HomeCards {
    HomeCards {
        projects: vec![decoded::<ProjectSummary>(project("p1"))],
        tasks,
        calls,
    }
}

fn ids(home: &HomeCards) -> HashSet<String> {
    sayable(home).into_iter().map(|(id, ..)| id).collect()
}

#[test]
fn says_a_call_and_a_task_ready_as_they_come_and_never_what_was_there_when_it_opened() {
    let first = home(vec![asked("a", "permission")], vec![]);
    // Nothing was seen yet: what waits when the edge opens isn't news.
    assert_eq!(came_in(&first, None), None);
    let seen = ids(&first);
    assert_eq!(came_in(&first, Some(&seen)), None);

    let more = home(
        vec![asked("a", "permission"), asked("b", "question")],
        vec![],
    );
    let said = came_in(&more, Some(&seen)).unwrap_or_else(|| panic!("a call came"));
    assert_eq!(
        (said.project.name.as_str(), said.kind.as_str()),
        ("kestrel", "Question")
    );

    let ready = home(
        vec![asked("a", "permission")],
        vec![work("done", json!({}))],
    );
    assert!(came_in(&ready, Some(&seen)).is_some());

    // One gone and nothing new isn't news, nor is a call of a project not known yet.
    assert_eq!(came_in(&home(vec![], vec![]), Some(&seen)), None);
    let unknown = HomeCards {
        projects: vec![],
        ..more
    };
    assert_eq!(came_in(&unknown, Some(&seen)), None);
}

/// Runs the store and the reads until nothing is read and the fake has nothing more to send.
fn idle(opened: &Opened) {
    let mut quiet = 0;
    for _ in 0..2_000 {
        opened.runtime.run();
        let busy = opened.workspace.synced().busy();
        if busy.gathering {
            quiet = 0;
            opened.runtime.adjust(GATHER);
        } else if !busy.reading && opened.fake.drained() {
            quiet += 1;
            if quiet >= 8 {
                return;
            }
        } else {
            quiet = 0;
        }
        opened.runtime.adjust(1);
    }
    panic!("the store never settled");
}

fn edge() -> (Opened, EdgeModel, String) {
    let opened = opened();
    let project_id = opened.fake.add_project("kestrel", ChangeOptions::default());
    let task = opened
        .fake
        .add_task(&project_id, "Add a retry", ChangeOptions::default());
    opened.fake.deliver();
    let listed = project(&project_id);
    opened.calls.answer("ListProjects", move |_| {
        Ok(json!({ "cursor": 1, "projects": [listed] }))
    });
    let model = EdgeModel::new(opened.workspace.clone(), &opened.scope);
    (opened, model, task)
}

fn settle(opened: &Opened, model: &mut EdgeModel) {
    for _ in 0..2 {
        idle(opened);
        model.refresh();
    }
}

#[test]
fn lists_the_stores_cards_while_it_is_followed_and_never_says_the_person_looked_at_the_home() {
    let (opened, mut model, task) = edge();
    settle(&opened, &mut model);
    assert!(model.home().is_none(), "nothing is read until it is asked");
    model.follow(true);
    settle(&opened, &mut model);
    let home = model.home().unwrap_or_else(|| panic!("the cards"));
    let tasks: Vec<&str> = home
        .tasks
        .iter()
        .map(|work| work.task.task_id.as_str())
        .collect();
    assert_eq!(tasks, [task.as_str()]);
    // Nothing of its cards moved since: nothing else to show; and one more has.
    assert!(!model.refresh());
    let project_id = home.projects[0].id.clone();
    (opened.fake).add_task(&project_id, "Tidy up", ChangeOptions::default());
    opened.fake.deliver();
    idle(&opened);
    assert!(model.refresh());
    assert!(!model.refresh());
    model.follow(false);
    settle(&opened, &mut model);
    assert!(opened.calls.made_of("LeftHome").is_empty());
    assert!(opened.calls.made_of("GetHome").is_empty());
}

#[test]
fn folds_a_call_answered_here_until_the_edge_closes_and_brings_one_back_that_didnt_go_through() {
    let (opened, mut model, _) = edge();
    model.follow(true);
    settle(&opened, &mut model);
    opened
        .calls
        .refuse("Answer", ErrorCode::NotFound(ErrorCodeNotFound::default()));
    let went = model.answer(asked("a", "permission"), true);
    assert_eq!(model.answered().len(), 1, "quiet at once");
    let answered = std::rc::Rc::new(std::cell::Cell::new(None));
    let said = answered.clone();
    opened
        .scope
        .detach(async move { said.set(Some(went.await)) });
    idle(&opened);
    assert_eq!(answered.get(), Some(false));
    model.came_back("a");
    assert!(model.answered().is_empty());
    assert!(model.error().is_some_and(|why| !why.is_empty()));
    // Closed, what went wrong goes too.
    model.closed();
    assert_eq!(model.error(), None);
    assert_eq!(SAY_FOR, 4_200);
}
