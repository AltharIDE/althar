//! The open tabs, kept warm (`features/tabs/warm.ts`): read once the window has opened, and as a tab opens, never on the
//! way to one.
mod support;

use std::collections::BTreeMap;

use althar_contract::ProjectSummary;
use althar_window::features::tabs::warm::Warm;
use althar_window::navigation::tabs::{Kept, TabPlace};
use serde_json::{Value, json};
use support::{Opened, opened};

fn project(id: &str) -> ProjectSummary {
    serde_json::from_value(json!({
        "id": id, "name": id, "slug": id, "ink": "teal", "lastWorkAt": "2026-10-05T09:00:00.000Z",
        "repository": "/code/kestrel", "repositories": ["kestrel"], "worktrees": "/w", "tasks": 1,
        "running": 0, "yours": 0, "working": 0, "usageLimit": "move", "rotateAccounts": true,
        "onlyAccounts": null, "coordinatorThreadId": format!("{id}-thread"),
    }))
    .expect("a project")
}

fn kept(open: &[&str], thread: Option<(&str, &str)>) -> Kept {
    Kept {
        open: open.iter().map(|id| (*id).to_owned()).collect(),
        places: thread
            .map(|(id, thread_id)| {
                let thread_id = thread_id.to_owned();
                (id.to_owned(), TabPlace::Thread { thread_id })
            })
            .into_iter()
            .collect::<BTreeMap<_, _>>(),
        ..Default::default()
    }
}

/// How often each call was made, in the order each was first.
fn asked(opened: &Opened) -> Vec<(String, Value)> {
    opened.runtime.run();
    (opened.calls.made().into_iter())
        .map(|made| (made.tag.to_string(), made.payload))
        .collect()
}

fn asks_of(made: &[(String, Value)], tag: &str) -> usize {
    made.iter().filter(|(one, _)| one == tag).count()
}

#[test]
fn reads_every_open_tab_once_the_window_has_opened_and_the_agents_with_them() {
    let opened = opened();
    let mut warm = Warm::new(opened.workspace.clone());
    let projects = [project("p1"), project("p2")];
    let tabs = kept(&["p1", "p2", "gone"], Some(("p1", "th1")));
    // The thread a tab was left on, and the coordinator's of one left on its project: their items are read too.
    assert_eq!(warm.keep(Some(&tabs), &projects), ["th1", "p2-thread"]);
    let made = asked(&opened);
    assert_eq!(asks_of(&made, "GetCoordinator"), 2, "{made:?}");
    assert_eq!(asks_of(&made, "GetProjectRules"), 2);
    assert_eq!(asks_of(&made, "GetAutomations"), 2);
    assert_eq!(asks_of(&made, "GetThread"), 1);
    assert_eq!(asks_of(&made, "ListConnections"), 1);
    assert_eq!(asks_of(&made, "Status"), 1);
    assert_eq!(asks_of(&made, "GetModels"), 1);
    // Nothing moved: nothing is read again.
    assert!(warm.keep(Some(&tabs), &projects).is_empty());
    assert_eq!(asked(&opened).len(), made.len());
}

#[test]
fn reads_a_tab_as_it_opens_and_only_what_is_new_of_one_that_moved() {
    let opened = opened();
    let mut warm = Warm::new(opened.workspace.clone());
    let projects = [project("p1"), project("p2")];
    warm.keep(Some(&kept(&["p1"], None)), &projects);
    let before = asked(&opened).len();
    warm.keep(Some(&kept(&["p1", "p2"], None)), &projects);
    let made = asked(&opened);
    assert_eq!(made.len() - before, 3, "{made:?}");
    warm.keep(Some(&kept(&["p1", "p2"], Some(("p2", "th2")))), &projects);
    let moved = asked(&opened);
    assert_eq!(moved.len() - made.len(), 1);
    assert_eq!(asks_of(&moved, "GetThread"), 1);
}

#[test]
fn asks_no_models_of_a_workspace_with_no_project() {
    let opened = opened();
    let mut warm = Warm::new(opened.workspace.clone());
    assert!(warm.keep(None, &[]).is_empty());
    let made = asked(&opened);
    assert_eq!(asks_of(&made, "Status"), 1);
    assert_eq!(made.len(), 1, "{made:?}");
}
