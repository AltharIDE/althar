//! What is heard of a thread now, apart from its items (`useThreadHeard`): only while it shows, and what its commands
//! print read again where a watch broke, or it was hidden, meanwhile.

mod support;

use std::sync::Arc;

use althar_contract::HeardLiveLaneEvent;
use althar_store::screens::Thread;
use althar_store::wire::KeptObject;
use althar_window::shared::conversation::LiveThread;
use serde_json::{Value, json};
use support::{Opened, opened};

/// The thread `t1` with a command of its agent's running.
fn running(opened: &Opened) -> Arc<Thread> {
    let command = KeptObject::from_json(json!({
        "kind": "item", "id": "run", "threadId": "t1", "at": 1,
        "item": {
            "id": "run", "kind": "tool_call", "sequence": 1, "agentId": "claude-code",
            "createdAt": "2026-06-10T10:00:00.000Z",
            "content": {
                "title": "npm test", "toolKind": "execute", "status": "in_progress", "command": "npm test",
                "locations": [], "declined": false, "pictures": [], "files": [], "output": null, "exit": null,
            },
        },
    }))
    .unwrap_or_else(|failed| panic!("an item: {failed}"));
    let synced = opened.workspace.synced();
    let empty = synced
        .store()
        .screens()
        .thread("t1")
        .read(&synced.snapshot());
    Arc::new(Thread {
        items: vec![Arc::new(command)],
        ..(*empty).clone()
    })
}

fn event(event: Value) -> HeardLiveLaneEvent {
    serde_json::from_value(event).unwrap_or_else(|failed| panic!("an event: {failed}"))
}

fn printed(live: &LiveThread) -> Option<String> {
    live.printed(&live.items())
        .get("run")
        .map(|so_far| so_far.text.clone())
}

#[test]
fn a_hidden_thread_hears_nothing_and_draws_nothing_and_reads_what_was_printed_as_it_shows_again() {
    let opened = opened();
    opened.calls.answer("ReadOutput", |_| {
        Ok(json!({ "text": "one\n", "dropped": 0 }))
    });
    let live = LiveThread::new(opened.workspace.clone(), "t1", &opened.scope);
    live.set_shown(true);
    live.read(&running(&opened), true, None);
    opened.runtime.run();
    assert_eq!(printed(&live).as_deref(), Some("one\n"));

    live.set_shown(false);
    let told = opened.told.get();
    opened.workspace.live().heard(&event(json!({
        "_tag": "Output", "threadId": "t1", "itemId": "run", "text": "one\ntwo\n", "dropped": 0,
    })));
    opened.runtime.run();
    assert_eq!(opened.told.get(), told, "nobody sees it");

    opened.calls.answer("ReadOutput", |_| {
        Ok(json!({ "text": "one\ntwo\nthree\n", "dropped": 0 }))
    });
    live.set_shown(true);
    opened.runtime.run();
    assert_eq!(printed(&live).as_deref(), Some("one\ntwo\nthree\n"));
}

#[test]
fn a_running_command_is_read_again_once_the_watch_that_broke_listens_again() {
    let opened = opened();
    opened.calls.answer("ReadOutput", |_| {
        Ok(json!({ "text": "one\n", "dropped": 0 }))
    });
    let live = LiveThread::new(opened.workspace.clone(), "t1", &opened.scope);
    live.set_shown(true);
    live.read(&running(&opened), true, None);
    opened.runtime.run();

    opened.calls.answer("ReadOutput", |_| {
        Ok(json!({ "text": "one\nmissed\n", "dropped": 0 }))
    });
    opened.workspace.feed().refused();
    opened.workspace.feed().watch_started();
    opened.runtime.run();
    assert_eq!(printed(&live).as_deref(), Some("one\nmissed\n"));
}
