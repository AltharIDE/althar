//! A project's own screens, made as the window makes them: what a visit to their address keeps, and what is said from under
//! the board.

#![cfg(feature = "views")]

mod code_fixtures;
mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{HERE, Workspaces};
use althar_contract::CoordinatorSnapshot;
use althar_store::sync::Options;
use althar_store::testing::TestRuntime;
use althar_window::features::automations::view::AutomationsScreen;
use althar_window::features::board::screen::BoardScreen;
use althar_window::features::project::room::ProjectRoom;
use althar_window::features::project::talk_view::{Said, TalkScreen};
use althar_window::navigation::place::ProjectSearch;
use althar_window::navigation::{At, Place};
use althar_window::shared::code::view::CodeBeside;
use althar_window::shared::conversation::{Conversation, ConversationOf};
use althar_window::state::Saved;
use althar_window::views::live::Live;
use althar_window::views::window::{Screen, WindowView};
use althar_window::views::{Goes, host, preferences};
use code_fixtures::{Choice, retry, task_place};
use gpui_kit::{AppContext as _, TestAppContext};
use serde_json::json;
use support::opened;

/// Come back to from a task, or opened again from its card: what is half written on its page is there.
#[gpui_kit::test]
fn an_automation_visited_again_while_it_is_open_keeps_its_page(cx: &mut TestAppContext) {
    cx.update(althar_kit::init);
    let opened = opened();
    let live = cx.update(|cx| Live::new(opened.workspace.clone(), cx));
    let store = cx.update(|cx| preferences(&host(cx), cx));
    let screen = cx.update(|cx| {
        cx.new(|cx| {
            let (goes, saved) = (Goes::new(|_, _| {}), Saved::in_memory());
            AutomationsScreen::new("p1", &live, &store, goes, saved, None, cx)
        })
    });
    let visit = |id: &'static str, cx: &mut TestAppContext| {
        screen.update(cx, |screen, cx| {
            screen.visit(id, cx);
            (screen.opened(), screen.asked())
        })
    };
    for one in ["new", "a1"] {
        let was = visit(one, cx);
        assert_eq!(was.1.as_deref(), Some(one));
        assert_eq!(visit(one, cx), was, "{one}");
    }
    // Another is a page of its own.
    let was = visit("a1", cx);
    assert_ne!(visit("a2", cx).0, was.0);
}

/// Under the board, a message that waits on its image isn't said yet: the conversation doesn't take the board's place.
#[gpui_kit::test]
fn what_cant_go_yet_from_under_the_board_isnt_said(cx: &mut TestAppContext) {
    cx.update(althar_kit::init);
    let opened = opened();
    opened.calls.accept("Send");
    let live = cx.update(|cx| Live::new(opened.workspace.clone(), cx));
    let store = cx.update(|cx| preferences(&host(cx), cx));
    let head: CoordinatorSnapshot = serde_json::from_value(json!({
        "cursor": 3, "earlier": false, "host": null, "items": [], "launches": [],
        "project": { "id": "p1", "name": "kestrel" }, "runnables": [], "session": null, "threadId": "thc",
        "view": {
            "clearable": true, "cleared": false, "earlierOpen": false, "forgettable": true, "from": null,
            "version": 1,
        },
    }))
    .expect("a head");
    let read = serde_json::to_value(&head).expect("a head");
    opened
        .calls
        .answer("GetCoordinator", move |_| Ok(read.clone()));
    let of = ConversationOf {
        head: keys::coordinator("p1"),
        thread_id: Some("thc".to_owned()),
        pick_starts: false,
    };
    let conversation = Conversation::new(opened.workspace.clone(), of, &opened.scope, false);
    (opened.workspace.reads())
        .set::<CoordinatorSnapshot>(&keys::coordinator("p1").key, move |_| Some(head));
    let room = ProjectRoom::new(
        opened.workspace.clone(),
        "p1",
        conversation.clone(),
        &opened.scope,
    );
    let (goes, saved) = (Goes::new(|_, _| {}), Saved::in_memory());
    let talk = cx.update(|cx| {
        let board = cx.new(|cx| {
            let (live, goes, saved) = (live.clone(), goes.clone(), saved.clone());
            BoardScreen::new("p1".to_owned(), live, goes, saved, room, &store, cx)
        });
        cx.new(|cx| TalkScreen::new("thc", conversation, live, goes, saved, &store, board, cx))
    });
    let said = Rc::new(Cell::new(0));
    let hears = said.clone();
    let _hearing =
        cx.update(|cx| cx.subscribe(&talk, move |_, _: &Said, _| hears.set(hears.get() + 1)));
    let model = talk.read_with(cx, |talk, _| talk.model().clone());
    let composer = talk.read_with(cx, |talk, _| talk.composer().clone());
    let submit = |cx: &mut TestAppContext| {
        composer.update(cx, |composer, cx| composer.submit("Like this", false, cx));
        cx.run_until_parked();
    };
    let reading = model.images().begin_images(&["shot.png".to_owned()]);
    submit(cx);
    assert_eq!(said.get(), 0);
    model.images().remove_image(&reading[0]);
    submit(cx);
    assert_eq!(said.get(), 1);
}

/// The window's own: the way back from a task names the automation open as the person left, not the one its address
/// asked for.
#[gpui_kit::test]
fn the_way_back_from_a_task_is_to_the_automation_left_open(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        althar_window::views::init(cx);
    });
    let runtime = TestRuntime::new();
    let workspaces = Workspaces::new();
    workspaces.add(HERE, true);
    let host = cx.update(|cx| host(cx));
    let (on, saved, runs) = (workspaces.clone(), Saved::in_memory(), runtime.runtime());
    let (window, cx) =
        cx.add_window_view(move |_, cx| WindowView::new(HERE, on, saved, host, runs, cx));
    let opening = workspaces.open(HERE, runtime.runtime(), Options::default());
    assert!(runtime.at_once(opening).is_some());
    cx.run_until_parked();
    let on = |automation: &str| {
        let search = ProjectSearch {
            room: Some("automations".into()),
            section: None,
            automation: Some(automation.into()),
        };
        let project_id = "p1".into();
        Place::on(HERE, At::Project { project_id, search })
    };
    window.update(cx, |window, cx| window.go(on("a1"), cx));
    let project = window.read_with(cx, |window, _| match window.asked_screen() {
        Some(Screen::Board(project)) => project.clone(),
        _ => panic!("no project"),
    });
    // As the window tells it once it shows; then, from the tab, a new one is begun.
    project.update(cx, |project, cx| {
        let At::Project { search, .. } = on("a1").at else {
            unreachable!("a project's place")
        };
        project.visited(&search, 1, cx);
        let automations = project.automations().clone();
        automations.update(cx, |automations, cx| automations.open_new(None, cx));
    });
    window.update(cx, |window, cx| {
        window.go(Place::thread("t1").in_workspace(HERE), cx);
    });
    let back = window.read_with(cx, |window, cx| match window.asked_screen() {
        Some(Screen::Thread(task)) => task.read(cx).back_to().0,
        _ => panic!("no task"),
    });
    assert_eq!(back, on("new"));
}

/// Each message of a thread is given what its names are found to be, and is drawn again as that is another: as some are found, or
/// one opens beside the thread, and not for the rest the thread is told of.
#[gpui_kit::test]
fn a_thread_s_messages_are_told_as_what_they_name_is_found(cx: &mut TestAppContext) {
    cx.update(althar_kit::init);
    let opened = opened();
    opened.calls.answer("FindCode", |payload| {
        let asked = payload["messages"].as_array().map_or(0, Vec::len);
        let messages = vec![json!({ "found": [retry()] }); asked];
        Ok(json!({ "place": task_place(), "messages": messages }))
    });
    opened.calls.answer("ListEditors", |_| Ok(json!([])));
    let cx = cx.add_empty_window();
    let code = cx.update(|_, cx| {
        let (workspace, choice) = (opened.workspace.clone(), Rc::new(Choice::default()));
        CodeBeside::new(workspace, None, "th1", choice, &opened.scope, cx)
    });
    let finds = |names: &[&'static str], cx: &mut gpui_kit::VisualTestContext| {
        let names: Vec<_> = names.iter().map(|name| (*name).into()).collect();
        let shell = code.shell().code.expect("its code");
        cx.update(|window, cx| (shell.found)(&names, window, cx))
            .is_some()
    };
    assert!(!finds(&["src/retry.ts:2"], cx), "it is looked for");
    opened.runtime.run();
    let looked = code.said();
    assert_eq!(code.said(), looked, "nothing since");
    assert!(finds(&["src/retry.ts:2"], cx), "found");
    assert_eq!(code.said(), looked, "and given");
    // Another message's, looked for and then found.
    assert!(!finds(&["src/retry.ts:2", "other.ts"], cx));
    assert_eq!(code.said(), looked);
    opened.runtime.run();
    let found = code.said();
    assert_ne!(found, looked);
    opened.scope.changed();
    assert_eq!(code.said(), found);
}
