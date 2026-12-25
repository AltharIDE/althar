//! A project's own screens, made as the window makes them: what a visit to their address keeps, and what is said from under
//! the board.

#![cfg(feature = "views")]

mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_contract::CoordinatorSnapshot;
use althar_window::features::automations::view::AutomationsScreen;
use althar_window::features::board::screen::BoardScreen;
use althar_window::features::project::room::ProjectRoom;
use althar_window::features::project::talk_view::{Said, TalkScreen};
use althar_window::shared::conversation::{Conversation, ConversationOf};
use althar_window::state::Saved;
use althar_window::views::live::Live;
use althar_window::views::{Goes, host, preferences};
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
