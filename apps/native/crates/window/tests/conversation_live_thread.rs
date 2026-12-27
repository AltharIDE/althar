//! What is heard of a thread now, apart from its items (`useThreadHeard`): only while it shows, and what its commands
//! print read again where a watch broke, or it was hidden, meanwhile.

mod support;

use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::{Read, ReadKey};
use althar_contract::HeardLiveLaneEvent;
use althar_contract::{CoordinatorSnapshotAccepting, SessionSummary, ThreadItem};
use althar_store::screens::Thread;
use althar_store::wire::KeptObject;
use althar_window::shared::composer::unstarted_send::WAIT;
use althar_window::shared::conversation::LiveThread;
use althar_window::shared::conversation::model::{Conversation, ConversationOf, Head};
use althar_window::shared::items::model::{Accepting, Sendings, Session, reading_locally_of};
use futures_lite::future::FutureExt as _;
use serde::Deserialize;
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

/// A thread's head, as small as a test needs it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Talk {
    thread_id: String,
    session: Option<SessionSummary>,
    #[serde(default)]
    cursor: i64,
}

impl Head for Talk {
    fn thread_id(&self) -> &str {
        &self.thread_id
    }
    fn session(&self) -> Option<&SessionSummary> {
        self.session.as_ref()
    }
    fn accepting(&self) -> Option<&CoordinatorSnapshotAccepting> {
        Some(&CoordinatorSnapshotAccepting::Now)
    }
    fn cursor(&self) -> i64 {
        self.cursor
    }
}

/// A conversation on `t1`, whose agent has no session yet.
fn talking(opened: &Opened) -> Conversation<Talk> {
    opened.calls.answer("GetThread", |_| {
        Ok(json!({ "threadId": "t1", "session": null }))
    });
    let calls = opened.calls.clone();
    let head = Read::new(
        ReadKey::new("thread").of("t1".to_owned()),
        move |_, lane| {
            let asked = althar_client::CallPort::request(
                &calls,
                "GetThread",
                json!({ "threadId": "t1" }),
                lane,
            );
            async move {
                Ok(serde_json::from_value::<Talk>(asked.await?)
                    .unwrap_or_else(|failed| panic!("a head: {failed}")))
            }
            .boxed_local()
        },
    );
    let of = ConversationOf {
        head,
        thread_id: Some("t1".into()),
        pick_starts: true,
    };
    let conversation = Conversation::new(opened.workspace.clone(), of, &opened.scope, true);
    opened.runtime.run();
    conversation
}

/// The thread with what was said, by `id`: the press's copy of it, or the store's own, which waits to be claimed.
fn said(opened: &Opened, id: &str, state: &str) -> Arc<Thread> {
    let message = KeptObject::from_json(json!({
        "kind": "item", "id": id, "threadId": "t1", "at": 1,
        "item": {
            "id": id, "kind": "user_message", "sequence": 1, "agentId": null,
            "createdAt": "2026-06-10T10:00:00.000Z",
            "content": { "text": "Why does it wait?", "links": [], "pictures": [], "files": [] },
            "input": { "state": state, "interrupting": false },
        },
    }))
    .unwrap_or_else(|failed| panic!("an item: {failed}"));
    let empty = running(opened);
    Arc::new(Thread {
        items: vec![Arc::new(message)],
        ..(*empty).clone()
    })
}

/// Sends, and draws the thread as the press shows it and then as the store has it: what the window takes for being read.
fn sent(opened: &Opened) -> (Conversation<Talk>, LiveThread, Sendings) {
    let conversation = talking(opened);
    let live = LiveThread::new(opened.workspace.clone(), "t1", &opened.scope);
    let mut sendings = Sendings::default();
    for (id, state) in [("cmd-1", "delivered"), ("m-9", "queued")] {
        live.read(&said(opened, id, state), false, None);
        drawn(&conversation, &live, &mut sendings);
    }
    (conversation, live, sendings)
}

/// Draws the thread: whether its message is taken for being read.
fn drawn(conversation: &Conversation<Talk>, live: &LiveThread, sendings: &mut Sendings) -> bool {
    let items = live.shown(conversation, None, sendings);
    let last: &ThreadItem = items.last().unwrap_or_else(|| panic!("a message"));
    sendings.locally_reading(last)
}

#[test]
fn what_was_sent_is_in_the_queue_again_where_no_session_comes_to_read_it() {
    let opened = opened();
    let (conversation, live, mut sendings) = sent(&opened);
    opened.runtime.adjust(WAIT - 1);
    assert!(
        drawn(&conversation, &live, &mut sendings),
        "one may still come"
    );
    let told = opened.told.get();
    opened.runtime.adjust(1);
    assert!(
        opened.told.get() > told,
        "drawn again, though nothing else moved"
    );
    assert!(!drawn(&conversation, &live, &mut sendings));
}

#[test]
fn what_was_sent_is_still_being_read_where_the_head_read_again_has_a_session() {
    let opened = opened();
    let (conversation, live, mut sendings) = sent(&opened);
    // It came unheard: only the head read once the wait is over says so.
    opened.calls.answer("GetThread", |_| {
        Ok(json!({ "threadId": "t1", "session": {
            "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "model": "opus",
            "effort": "high", "models": [], "held": true, "state": "starting", "turnRunning": false,
            "turnStartedAt": null, "turnEndedAt": null, "background": [], "account": null, "context": null,
        } }))
    });
    opened.runtime.adjust(WAIT);
    assert!(!conversation.session_absent());
    assert!(drawn(&conversation, &live, &mut sendings));
    // Nor is it put back later: the wait went with the absence.
    opened.runtime.adjust(WAIT * 2);
    assert!(drawn(&conversation, &live, &mut sendings));
}

#[test]
fn what_was_sent_with_nothing_ahead_is_the_turns_that_runs_until_the_store_says_so_or_too_long_goes_by()
 {
    let opened = opened();
    let (conversation, live, mut sendings) = sent(&opened);
    opened.calls.answer("GetThread", |_| {
        Ok(json!({ "threadId": "t1", "session": {
            "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "model": "opus",
            "effort": "high", "models": [], "held": true, "state": "active", "turnRunning": true,
            "turnStartedAt": null, "turnEndedAt": null, "background": [], "account": null, "context": null,
        } }))
    });
    opened.scope.detach(conversation.read_head());
    opened.runtime.run();
    let waiting = |live: &LiveThread, sendings: &Sendings| {
        let running = Session {
            turn_running: true,
            held: true,
            state: "active",
        };
        let accepting = Some(Accepting::Queued);
        let shown = sendings.queue_shown(Some(running), false, accepting, &live.items());
        let locally = reading_locally_of(Some(running), accepting, false);
        sendings.queued_of(&live.items(), shown, locally).len()
    };
    assert!(drawn(&conversation, &live, &mut sendings));
    assert_eq!(waiting(&live, &sendings), 0, "its turn runs");

    // Behind another's turn after all, it waits in the queue.
    opened.runtime.adjust(WAIT);
    assert!(!drawn(&conversation, &live, &mut sendings));
    assert_eq!(waiting(&live, &sendings), 1);
}

#[test]
fn a_thread_with_a_message_taken_back_has_the_same_items_until_they_move() {
    let opened = opened();
    let (conversation, live, mut sendings) = sent(&opened);
    assert!(conversation.take_back("m-9", || {}));
    let taken = live.shown(&conversation, None, &mut sendings);
    let again = live.shown(&conversation, None, &mut sendings);
    assert!(Rc::ptr_eq(&taken, &again), "nothing of it is drawn anew");
    live.read(&said(&opened, "m-10", "queued"), false, None);
    let moved = live.shown(&conversation, None, &mut sendings);
    assert!(!Rc::ptr_eq(&taken, &moved));
}

#[test]
fn what_streams_is_told_apart_from_what_else_changes_where_its_view_hears_it_so() {
    let opened = opened();
    let words = std::rc::Rc::new(std::cell::Cell::new(0));
    let told = words.clone();
    let scope = opened
        .scope
        .clone()
        .streaming_to(move || told.set(told.get() + 1));
    let live = LiveThread::new(opened.workspace.clone(), "t1", &scope);
    live.set_shown(true);
    live.read(&running(&opened), true, None);
    opened.runtime.run();
    let (before, else_told) = (words.get(), opened.told.get());
    let moved = althar_window::model::moved();
    opened.workspace.live().heard(&event(json!({
        "_tag": "Output", "threadId": "t1", "itemId": "run", "text": "one\n", "dropped": 0,
    })));
    assert_eq!(words.get(), before + 1);
    assert_eq!(opened.told.get(), else_told, "its composer isn't drawn");
    assert_eq!(althar_window::model::moved(), moved, "no other part is");
    scope.changed();
    assert_eq!(opened.told.get(), else_told + 1);
}

/// How many of its items show of `thread`, read with its head.
fn read_with_head(conversation: &Conversation<Talk>, live: &LiveThread, thread: &Thread) -> usize {
    live.read_with(conversation, &Arc::new(thread.clone()), false, None);
    live.items().len()
}

/// The thread `t1` as it was, and with what its agent began of it since, while its head is read for that.
fn moved_with_its_head(opened: &Opened) -> (Conversation<Talk>, LiveThread, Thread) {
    let conversation = talking(opened);
    let live = LiveThread::new(opened.workspace.clone(), "t1", &opened.scope);
    let was = said(opened, "m-9", "delivered");
    assert_eq!(read_with_head(&conversation, &live, &was), 1);
    let mut now = (*was).clone();
    now.items.extend(running(opened).items.iter().cloned());
    opened.calls.hold("GetThread");
    opened.scope.detach(conversation.read_head());
    opened.runtime.run();
    (conversation, live, now)
}

#[test]
fn what_came_waits_for_the_head_read_with_it_and_shows_as_it_lands() {
    let opened = opened();
    let (conversation, live, now) = moved_with_its_head(&opened);
    assert_eq!(read_with_head(&conversation, &live, &now), 1, "it waits");
    assert_eq!(read_with_head(&conversation, &live, &now), 1, "still");
    let told = opened.told.get();
    assert!(opened.calls.let_go("GetThread"));
    opened.runtime.run();
    assert!(opened.told.get() > told, "it is drawn again");
    assert_eq!(read_with_head(&conversation, &live, &now), 2);
}

#[test]
fn what_came_shows_though_its_head_could_not_be_read_or_another_read_is_under_way() {
    let opened = opened();
    let (conversation, live, now) = moved_with_its_head(&opened);
    assert_eq!(read_with_head(&conversation, &live, &now), 1);
    opened.scope.detach(conversation.read_head());
    opened.runtime.run();
    assert!(opened.calls.lose("GetThread"));
    opened.runtime.run();
    assert_eq!(opened.calls.held("GetThread"), 1, "the second is under way");
    assert_eq!(read_with_head(&conversation, &live, &now), 2);
}

#[test]
fn what_came_shows_with_the_head_read_with_it_though_another_read_began_before_it_landed() {
    let opened = opened();
    let (conversation, live, now) = moved_with_its_head(&opened);
    opened.calls.answer("GetThread", |_| {
        Ok(json!({ "threadId": "t1", "session": null, "cursor": 2 }))
    });
    opened.scope.detach(conversation.read_head());
    opened.runtime.run();
    assert!(opened.calls.let_go("GetThread"));
    opened.runtime.run();
    assert_eq!(opened.calls.held("GetThread"), 1, "the second is under way");
    assert_eq!(conversation.head().map(|head| head.cursor), Some(2));
    assert_eq!(read_with_head(&conversation, &live, &now), 2);
}

#[test]
fn what_the_person_presses_shows_at_once_though_the_head_is_being_read() {
    let opened = opened();
    let (conversation, live, now) = moved_with_its_head(&opened);
    assert_eq!(read_with_head(&conversation, &live, &now), 1);
    opened.calls.hold("Send");
    let saying = conversation.say("Now this", false, 2.0);
    opened.scope.detach(async move {
        saying.await;
    });
    assert_eq!(read_with_head(&conversation, &live, &now), 2);
}
