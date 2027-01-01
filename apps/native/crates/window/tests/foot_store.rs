//! The status line's store (`features/foot`: the renderer's `foot.test.tsx`, the describes `the status line’s store` and
//! `terminals’ names`, and `footShown.test.ts`): a terminal opened is there at once and its keys wait for its shell, then
//! go in order; one closed or a run dismissed is gone at once, and comes back with a line where the runtime couldn't
//! close or stop it; the runtime's lists keep it as they say it.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{
    ApiError, HeardEvent, HeardEventLaunches, HeardEventTerminals, Launch, LaunchEnded,
    ShownTerminal, TerminalChunk, TerminalChunkData, TerminalChunkExit,
};
use althar_window::features::foot::shown::FootShown;
use althar_window::features::foot::store::{
    Attach, Choice, FootStore, HEIGHT, TerminalKey, terminal_names,
};
use althar_window::model::moved;
use althar_window::state::Saved;
use serde_json::json;

use support::{Opened, opened};

type Callback = Rc<dyn Fn(TerminalChunk)>;
type Attachments = Rc<RefCell<Vec<(String, Callback)>>>;

fn launch(id: &str, ended: bool) -> Launch {
    Launch {
        id: id.into(),
        command: "bunx expo run:ios".into(),
        label: Some("iOS simulator".into()),
        started_at: "2026-11-18T22:00:00.000Z".into(),
        ended: ended.then(|| LaunchEnded {
            at: "x".into(),
            code: Some(1.0.into()),
            extra: Default::default(),
        }),
        runnable_id: Some("rnbl_ios".into()),
        r#where: "main".into(),
        ..Default::default()
    }
}

fn shell(id: &str, busy: bool, title: &str) -> ShownTerminal {
    ShownTerminal {
        id: id.into(),
        project_id: "proj_1".into(),
        folder: "/repo".into(),
        r#where: "althar".into(),
        title: title.into(),
        busy,
        started_at: "2026-11-18T22:00:00.000Z".into(),
        ..Default::default()
    }
}

fn terminals_said(terminals: Vec<ShownTerminal>) -> HeardEvent {
    HeardEvent::Terminals(HeardEventTerminals {
        project_id: "proj_1".into(),
        terminals,
        ..Default::default()
    })
}

fn launches_said(project_id: &str, launches: Vec<Launch>) -> HeardEvent {
    HeardEvent::Launches(HeardEventLaunches {
        project_id: project_id.into(),
        launches,
        ..Default::default()
    })
}

/// A refusal as the runtime sends one with no code, said as its message.
fn refusal(reason: &str, message: &str) -> Box<ApiError> {
    Box::new(
        serde_json::from_value(json!({ "_tag": "ApiError", "reason": reason, "message": message }))
            .expect("an error reads"),
    )
}

fn words_of(reason: &str, message: &str) -> String {
    Failed::of(refusal(reason, message)).words()
}

fn refuse(opened: &Opened, tag: &str, reason: &str, message: &'static str) {
    let reason = reason.to_owned();
    opened
        .calls
        .answer(tag, move |_| Err(Failed::of(refusal(&reason, message))));
}

/// What the runtime answers by default: no runs or terminals yet, every write kept, a terminal opened as it was asked.
fn answering(opened: &Opened) {
    opened.calls.answer("ListLaunches", |_| Ok(json!([])));
    opened.calls.answer("ListTerminals", |_| Ok(json!([])));
    for tag in [
        "WriteTerminal",
        "ResizeTerminal",
        "CloseTerminal",
        "StopLaunch",
        "ClearLaunch",
    ] {
        opened.calls.accept(tag);
    }
    opened.calls.answer("OpenTerminal", |payload| {
        let id = payload["id"].as_str().unwrap_or_default();
        Ok(serde_json::to_value(shell(id, false, "zsh")).expect("a terminal writes"))
    });
}

/// A store on the workspace's fake calls, and where its terminals' output was attached.
fn store_of(opened: &Opened, saved: &Saved) -> (FootStore, Attachments) {
    let attachments: Attachments = Rc::default();
    let attaching = attachments.clone();
    let attach: Attach = Rc::new(move |id, on| {
        attaching.borrow_mut().push((id, on));
        Box::new(())
    });
    let store = FootStore::new(&opened.scope, opened.calls.calls(), saved, "proj_1", attach);
    (store, attachments)
}

fn ids(store: &FootStore) -> Vec<String> {
    store
        .get()
        .terminals
        .iter()
        .map(|one| one.id.clone())
        .collect()
}

#[test]
fn shows_a_terminal_at_once_raised_and_sends_what_is_typed_to_its_shell_in_order_once_it_has_started()
 {
    let opened = opened();
    answering(&opened);
    opened.calls.hold("OpenTerminal");
    let (store, attachments) = store_of(&opened, &Saved::in_memory());
    opened.runtime.run();
    let id = store.open_terminal(Some("task_1"), None, "A task");
    let state = store.get();
    assert!(state.raised);
    assert_eq!(state.chosen, Some(Choice::terminal(&id)));
    assert_eq!(state.terminals.len(), 1);
    assert_eq!(
        (
            state.terminals[0].id.as_str(),
            state.terminals[0].r#where.as_str()
        ),
        (id.as_str(), "A task")
    );
    assert!(state.terminals[0].opening);
    assert_eq!(state.terminals[0].task_id.as_deref(), Some("task_1"));
    // Typed before its shell started: it waits.
    store.session_of(&id);
    store.typed(&id, "ls");
    store.typed(&id, "\r");
    opened.runtime.adjust(400);
    let made = opened.calls.made_of("OpenTerminal");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["id"], json!(id));
    assert_eq!(made[0]["projectId"], json!("proj_1"));
    assert_eq!(made[0]["taskId"], json!("task_1"));
    assert!(opened.calls.made_of("WriteTerminal").is_empty());
    assert!(opened.calls.let_go("OpenTerminal"));
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("WriteTerminal"),
        [json!({ "id": id, "data": "ls\r" })]
    );
    assert!(
        attachments
            .borrow()
            .iter()
            .any(|(attached, _)| *attached == id)
    );
    // The runtime's list, said before it opened, doesn't drop it.
    let shown: Vec<_> = store
        .get()
        .terminals
        .iter()
        .map(|one| (one.id.clone(), one.opening))
        .collect();
    assert_eq!(shown, [(id, false)]);
}

/// A view asks for its session each time it draws, and every view goes by how often anything changed: said to have, each frame
/// would bring the next.
#[test]
fn a_terminal_drawn_typed_in_or_sized_has_nothing_else_drawn_again() {
    let opened = opened();
    answering(&opened);
    let (store, _) = store_of(&opened, &Saved::in_memory());
    opened.runtime.run();
    let id = store.open_terminal(None, None, "A task");
    let session = store.session_of(&id);
    opened.runtime.adjust(400);
    opened.runtime.run();
    let was = moved();
    assert_eq!(store.session_of(&id), session);
    store.typed(&id, "ls\r");
    store.resized(&id, 100, 30);
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("WriteTerminal").len(), 1);
    assert_eq!(moved(), was);
}

#[test]
fn says_why_a_terminal_couldnt_start_in_it_and_keeps_it_to_close() {
    let opened = opened();
    answering(&opened);
    let message = "Althar couldn’t start zsh: no such folder";
    refuse(&opened, "OpenTerminal", "NotFound", message);
    let (store, _) = store_of(&opened, &Saved::in_memory());
    let id = store.open_terminal(None, None, "althar");
    opened.runtime.adjust(400);
    assert_eq!(
        store.get().terminals[0].failed.as_deref(),
        Some(words_of("NotFound", message).as_str())
    );
    assert!(store.printed(&id).contains(message));
    store.dismiss(Choice::terminal(&id));
    assert!(store.get().terminals.is_empty());
    opened.runtime.run();
    assert!(opened.calls.made_of("CloseTerminal").is_empty());
}

#[test]
fn closes_a_terminal_at_once_and_lowers_the_drawer_once_nothing_is_left_to_show() {
    let opened = opened();
    answering(&opened);
    opened.calls.answer("ListTerminals", |_| {
        Ok(json!([shell("term_000001", false, "zsh")]))
    });
    let (store, _) = store_of(&opened, &Saved::in_memory());
    opened.runtime.run();
    assert_eq!(store.get().terminals.len(), 1);
    store.press(Choice::terminal("term_000001"));
    assert!(store.get().raised);
    store.dismiss(Choice::terminal("term_000001"));
    let state = store.get();
    assert!(state.terminals.is_empty());
    assert!(!state.raised);
    assert_eq!(state.chosen, None);
    opened.runtime.run();
    let made = opened.calls.made_of("CloseTerminal");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["id"], json!("term_000001"));
}

#[test]
fn brings_a_terminal_back_with_a_line_drawn_again_from_what_it_kept_where_the_runtime_didnt_close_it()
 {
    let opened = opened();
    answering(&opened);
    opened.calls.answer("ListTerminals", |_| {
        Ok(json!([shell("term_000001", true, "bun")]))
    });
    let message = "Althar’s runtime isn’t answering.";
    refuse(&opened, "CloseTerminal", "Unavailable", message);
    let (store, attachments) = store_of(&opened, &Saved::in_memory());
    opened.runtime.run();
    assert_eq!(store.get().terminals.len(), 1);
    let was = store.session_of("term_000001");
    store.dismiss(Choice::terminal("term_000001"));
    assert!(store.get().terminals.is_empty());
    opened.runtime.run();
    assert_eq!(store.get().problem, Some(words_of("Unavailable", message)));
    let back: Vec<_> = store
        .get()
        .terminals
        .iter()
        .map(|one| (one.id.clone(), one.busy))
        .collect();
    assert_eq!(back, [("term_000001".to_owned(), true)]);
    // Its old session went with the close: shown again, it attaches afresh, and the runtime sends what it kept.
    assert_ne!(store.session_of("term_000001"), was);
    assert_eq!(attachments.borrow().len(), 2);
}

#[test]
fn keeps_a_terminal_closed_where_the_runtime_closed_it_or_had_no_such_shell() {
    let opened = opened();
    answering(&opened);
    opened.calls.answer("ListTerminals", |_| {
        Ok(json!([shell("term_000001", false, "zsh")]))
    });
    let (store, _) = store_of(&opened, &Saved::in_memory());
    opened.runtime.run();
    assert_eq!(store.get().terminals.len(), 1);
    store.dismiss(Choice::terminal("term_000001"));
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("CloseTerminal").len(), 1);
    // A list said before the runtime closed it still names it: it stays closed here.
    store.heard(&terminals_said(vec![shell("term_000001", false, "zsh")]));
    assert!(store.get().terminals.is_empty());
    assert_eq!(store.get().problem, None);
    store.heard(&terminals_said(vec![]));
    assert!(store.get().terminals.is_empty());
    assert_eq!(store.get().problem, None);
}

#[test]
fn stops_a_running_run_and_clears_one_that_ended_at_once_and_brings_one_back_with_a_line_where_the_runtime_said_no()
 {
    let opened = opened();
    answering(&opened);
    refuse(&opened, "StopLaunch", "NotFound", "It had already stopped.");
    let (store, _) = store_of(&opened, &Saved::in_memory());
    store.heard(&launches_said(
        "proj_1",
        vec![launch("launch_ios", false), launch("launch_sb", true)],
    ));
    store.heard(&launches_said("other", vec![]));
    assert_eq!(store.get().launches.len(), 2);
    store.dismiss(Choice::run("launch_sb"));
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("ClearLaunch")[0]["id"],
        json!("launch_sb")
    );
    store.dismiss(Choice::run("launch_ios"));
    assert!(store.get().launches.is_empty());
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("StopLaunch")[0]["id"],
        json!("launch_ios")
    );
    assert_eq!(
        store.get().problem,
        Some(words_of("NotFound", "It had already stopped."))
    );
    let back: Vec<_> = store
        .get()
        .launches
        .iter()
        .map(|one| one.id.clone())
        .collect();
    assert_eq!(back, ["launch_ios"]);
}

#[test]
fn raises_what_is_pressed_and_lowers_it_pressed_again() {
    let opened = opened();
    answering(&opened);
    let (store, _) = store_of(&opened, &Saved::in_memory());
    store.press(Choice::run("launch_ios"));
    let state = store.get();
    assert!(state.raised);
    assert_eq!(state.chosen, Some(Choice::run("launch_ios")));
    store.press(Choice::run("launch_ios"));
    assert!(!store.get().raised);
    store.set_height(420.0);
    assert_eq!(store.get().height, 420.0);
}

#[test]
fn starts_the_drawer_at_the_height_this_window_kept_where_it_is_one_the_drawer_can_be() {
    let opened = opened();
    answering(&opened);
    let saved = Saved::in_memory();
    saved.set("althar:foot-height", "520");
    assert_eq!(store_of(&opened, &saved).0.get().height, 520.0);
    saved.set("althar:foot-height", "90");
    let (store, _) = store_of(&opened, &saved);
    assert_eq!(store.get().height, HEIGHT);
    store.set_height(433.6);
    assert_eq!(saved.get("althar:foot-height").as_deref(), Some("434"));
}

#[test]
fn shows_the_next_one_along_where_what_is_shown_goes_and_lowers_once_nothing_is_left() {
    let opened = opened();
    answering(&opened);
    let (store, _) = store_of(&opened, &Saved::in_memory());
    store.heard(&launches_said(
        "proj_1",
        vec![launch("launch_ios", false), launch("launch_sb", false)],
    ));
    store.heard(&terminals_said(vec![shell("term_000001", false, "zsh")]));
    store.show(Choice::terminal("term_000001"));
    store.heard(&terminals_said(vec![]));
    let state = store.get();
    assert!(state.raised);
    assert_eq!(state.chosen, Some(Choice::run("launch_sb")));
    store.heard(&launches_said("proj_1", vec![launch("launch_ios", false)]));
    let state = store.get();
    assert!(state.raised);
    assert_eq!(state.chosen, Some(Choice::run("launch_ios")));
    store.heard(&launches_said("proj_1", vec![]));
    let state = store.get();
    assert!(!state.raised);
    assert_eq!(state.chosen, None);
}

#[test]
fn draws_what_a_shell_printed_and_that_it_ended_sizes_it_as_it_is_drawn_again_and_pastes_as_the_window_does()
 {
    let opened = opened();
    answering(&opened);
    let (store, attachments) = store_of(&opened, &Saved::in_memory());
    store.heard(&terminals_said(vec![shell("term_000001", false, "zsh")]));
    store.session_of("term_000001");
    let print = attachments.borrow()[0].1.clone();
    print(TerminalChunk::Data(TerminalChunkData {
        data: "ready\r\n".into(),
        ..Default::default()
    }));
    print(TerminalChunk::Exit(TerminalChunkExit {
        code: 130.0.into(),
        ..Default::default()
    }));
    let printed = store.printed("term_000001");
    assert!(printed.starts_with("ready\r\n"));
    assert!(printed.contains("[exited 130]"));
    store.resized("term_000001", 100, 30);
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("ResizeTerminal"),
        [json!({ "id": "term_000001", "cols": 100, "rows": 30 })]
    );
}

#[test]
fn is_closed_in_the_runtime_where_it_was_closed_as_it_opened_and_back_with_a_line_where_it_couldnt_be()
 {
    let opened = opened();
    answering(&opened);
    opened.calls.hold("OpenTerminal");
    let message = "Althar’s runtime isn’t answering.";
    refuse(&opened, "CloseTerminal", "Unavailable", message);
    let (store, _) = store_of(&opened, &Saved::in_memory());
    let id = store.open_terminal(None, None, "althar");
    opened.runtime.adjust(400);
    assert_eq!(opened.calls.made_of("OpenTerminal").len(), 1);
    store.dismiss(Choice::terminal(&id));
    assert!(store.get().terminals.is_empty());

    assert!(opened.calls.let_go("OpenTerminal"));
    opened.runtime.run();
    assert_eq!(store.get().problem, Some(words_of("Unavailable", message)));
    assert_eq!(opened.calls.made_of("CloseTerminal")[0]["id"], json!(id));
    assert_eq!(ids(&store), [id]);
    store.dismiss_problem();
    assert_eq!(store.get().problem, None);
}

#[test]
fn stands_through_a_list_the_runtime_said_before_it_opened_but_not_past_a_while() {
    let opened = opened();
    answering(&opened);
    opened.calls.hold("ListTerminals");
    let (store, _) = store_of(&opened, &Saved::in_memory());
    opened.runtime.run();
    let id = store.open_terminal(None, None, "althar");
    opened.runtime.adjust(400);
    let shown: Vec<_> = store
        .get()
        .terminals
        .iter()
        .map(|one| (one.id.clone(), one.opening))
        .collect();
    assert_eq!(shown, [(id.clone(), false)]);

    // The first read, asked before it opened, answers after it did.
    assert!(opened.calls.let_go("ListTerminals"));
    opened.runtime.run();
    assert_eq!(ids(&store), std::slice::from_ref(&id));
    store.heard(&terminals_said(vec![]));
    assert_eq!(ids(&store), std::slice::from_ref(&id));

    // A while on, the runtime's list is what stands: it ended there.
    assert!(store.has_session(&id));
    opened.runtime.adjust(3_001);
    store.heard(&terminals_said(vec![]));
    assert!(store.get().terminals.is_empty());
    assert!(!store.has_session(&id));
}

#[test]
fn ctrl_backtick_opens_a_terminal_raises_the_last_one_and_lowers_it_with_shift_a_new_one_always() {
    let opened = opened();
    answering(&opened);
    opened.calls.answer("ListTerminals", |_| {
        Ok(json!([shell("term_000001", false, "zsh")]))
    });
    let (store, _) = store_of(&opened, &Saved::in_memory());
    opened.runtime.run();
    assert_eq!(store.get().terminals.len(), 1);
    let raises = TerminalKey::Raise("term_000001".to_owned());
    assert_eq!(TerminalKey::of(&store.get(), false, true), raises);
    store.show(Choice::terminal("term_000001"));
    assert_eq!(
        TerminalKey::of(&store.get(), false, true),
        TerminalKey::Lower
    );
    // Hidden, the line is as good as closed: it is raised, never lowered.
    assert_eq!(TerminalKey::of(&store.get(), false, false), raises);
    assert_eq!(TerminalKey::of(&store.get(), true, true), TerminalKey::Open);
    store.lower();
    store.dismiss(Choice::terminal("term_000001"));
    assert_eq!(
        TerminalKey::of(&store.get(), false, true),
        TerminalKey::Open
    );
}

#[test]
fn names_each_by_where_it_is_numbered_where_two_are_in_the_same_place() {
    let names: Vec<String> = terminal_names([("a", "althar"), ("b", "A task"), ("c", "althar")])
        .into_values()
        .collect();
    assert_eq!(names, ["althar", "A task", "althar 2"]);
}

#[test]
fn shows_by_default_hides_at_once_and_keeps_the_choice_for_the_next_launch() {
    let saved = Saved::in_memory();
    let first = FootShown::new(&saved);
    assert!(first.shown());
    let heard = Rc::new(RefCell::new(Vec::<bool>::new()));
    let hearing = heard.clone();
    let told = first.clone();
    first.listen(move || hearing.borrow_mut().push(told.shown()));
    first.set(false);
    assert!(!first.shown());
    first.set(false);
    assert_eq!(*heard.borrow(), [false]);
    let relaunched = FootShown::new(&saved);
    assert!(!relaunched.shown());
    relaunched.set(true);
    assert!(FootShown::new(&saved).shown());
}
