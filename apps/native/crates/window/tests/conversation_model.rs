//! The renderer's `tests/renderer/shared/conversation/conversation.test.tsx`: what a conversation does as the person
//! talks in it, on a fake workspace's calls. The items a message shows as are the store's (`tests/models.rs`); here, what
//! goes, what is under way, and what is said where it fails.

mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::{Read, ReadKey};
use althar_client::{CallPort, Failed};
use althar_contract::{
    ApiError, CoordinatorSnapshotAccepting, ErrorCode, ErrorCodeNotFound, SessionSummary,
};
use althar_store::wire::CollectionKey;
use althar_window::shared::composer::attachments::Outgoing;
use althar_window::shared::conversation::model::{Conversation, ConversationOf, Head, SEND};
use althar_window::shared::items::images::sent_of;
use althar_window::shared::models::Choice;
use futures_lite::future::FutureExt;
use serde::Deserialize;
use serde_json::{Value, json};
use support::{Opened, opened};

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
        None
    }
    fn cursor(&self) -> i64 {
        self.cursor
    }
}

fn session(held: bool) -> Value {
    json!({
        "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "model": "opus", "effort": "high",
        "models": [], "held": held, "state": "idle", "turnRunning": false, "turnStartedAt": null,
        "turnEndedAt": null, "background": [], "account": null, "context": null,
    })
}

/// A conversation on thread `t1`, its head as `head` answers.
fn talking(opened: &Opened, head: Value, pick_starts: bool) -> Conversation<Talk> {
    opened.calls.answer("GetThread", move |_| Ok(head.clone()));
    let calls = opened.calls.clone();
    let read = Read::new(
        ReadKey::new("thread").of("t1".to_owned()),
        move |_, lane| {
            let asked = calls.request("GetThread", json!({ "threadId": "t1", "limit": 0 }), lane);
            async move {
                let value = asked.await?;
                Ok(serde_json::from_value::<Talk>(value)
                    .unwrap_or_else(|failed| panic!("a head: {failed}")))
            }
            .boxed_local()
        },
    );
    let conversation = Conversation::new(
        opened.workspace.clone(),
        ConversationOf {
            head: read,
            thread_id: Some("t1".into()),
            pick_starts,
        },
        &opened.scope,
        true,
    );
    opened.runtime.run();
    conversation
}

fn not_found() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

fn went(
    opened: &Opened,
    pressed: futures_lite::future::BoxedLocal<bool>,
) -> Rc<Cell<Option<bool>>> {
    let answer = Rc::new(Cell::new(None));
    let kept = answer.clone();
    opened
        .scope
        .detach(async move { kept.set(Some(pressed.await)) });
    answer
}

#[test]
fn a_message_is_on_its_way_from_the_press_until_its_head_is_read_again_after_it() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.accept("Send");
    opened.calls.hold("GetThread");
    let sent = went(&opened, conversation.send_now("Look at the tests", 4.0));
    assert!(
        conversation.pending(),
        "on its way in the frame it is pressed"
    );
    opened.runtime.run();
    let made = opened.calls.made_of("Send");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["body"], "Look at the tests");
    assert_eq!(made[0]["disposition"], "interrupt_and_continue");
    assert!(
        conversation.pending(),
        "still, until the head read after it is in"
    );
    assert!(opened.calls.let_go("GetThread"));
    opened.runtime.run();
    assert!(!conversation.pending());
    assert_eq!(sent.get(), Some(true));
    assert_eq!(conversation.error(), None);
}

#[test]
fn says_why_where_althar_didnt_take_what_was_said() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.refuse("Send", not_found());
    let sent = went(&opened, conversation.say("After this", false, 1.0));
    opened.runtime.run();
    assert_eq!(sent.get(), Some(false));
    assert_eq!(
        opened.calls.made_of("Send")[0]["disposition"],
        "after_current"
    );
    assert!(conversation.error().is_some_and(|why| !why.is_empty()));
    conversation.dismiss_error();
    assert_eq!(conversation.error(), None);
}

#[test]
fn says_try_again_is_on_its_way_as_a_send_is_until_its_head_is_read_again_after_it() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.accept("TryAgain");
    opened.calls.hold("GetThread");
    conversation.try_again();
    assert!(conversation.busy().contains(SEND));
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("TryAgain")[0]["threadId"], "t1");
    assert!(conversation.pending());
    opened.calls.let_go("GetThread");
    opened.runtime.run();
    assert!(!conversation.pending());
}

#[test]
fn takes_a_message_out_of_the_queue_at_once_and_puts_it_back_where_the_agent_had_it_already() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.refuse("TakeBack", not_found());
    let refused = Rc::new(Cell::new(false));
    let told = refused.clone();
    assert!(conversation.take_back("m1", move || told.set(true)));
    assert!(
        conversation.withdrawn("m1"),
        "out of the queue in the frame it is pressed"
    );
    opened.runtime.run();
    assert!(!conversation.withdrawn("m1"));
    assert!(refused.get());
    assert!(conversation.error().is_some());
}

#[test]
fn sends_a_message_waiting_its_turn_now_taking_it_back_first() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.accept("TakeBack");
    opened.calls.accept("Send");
    let unsent = Rc::new(Cell::new(false));
    let told = unsent.clone();
    conversation.send_queued_now("m1", "Now, please", 2.0, &Outgoing::default(), move || {
        told.set(true)
    });
    assert!(conversation.withdrawn("m1"));
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("TakeBack")[0]["itemId"], "m1");
    let send = &opened.calls.made_of("Send")[0];
    assert_eq!(
        (send["body"].as_str(), send["disposition"].as_str()),
        (Some("Now, please"), Some("interrupt_and_continue"))
    );
    assert!(!unsent.get());
}

#[test]
fn moves_the_lead_to_the_model_picked_and_hands_over_to_another_agent() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    for call in ["SetModel", "SetEffort"] {
        opened.calls.accept(call);
    }
    // The switch answers with the session it starts.
    opened.calls.answer("SwitchAgent", |_| Ok(json!("s2")));
    let taken = went(
        &opened,
        conversation.choose(Choice::new("claude-code", Some("sonnet"), Some("high"))),
    );
    opened.runtime.run();
    assert_eq!(taken.get(), Some(true));
    let model = &opened.calls.made_of("SetModel")[0];
    assert_eq!(
        (model["model"].as_str(), model["agentId"].as_str()),
        (Some("sonnet"), Some("claude-code"))
    );
    assert!(
        opened.calls.made_of("SetEffort").is_empty(),
        "its effort is as it was"
    );
    let switched = went(
        &opened,
        conversation.choose(Choice::new("codex", Some("gpt-5.2-codex"), None)),
    );
    opened.runtime.run();
    assert_eq!(switched.get(), Some(true));
    let switch = &opened.calls.made_of("SwitchAgent")[0];
    assert_eq!(
        (switch["agentId"].as_str(), switch["model"].as_str()),
        (Some("codex"), Some("gpt-5.2-codex"))
    );
}

#[test]
fn starts_the_agent_picked_with_no_lead_where_its_screen_picks_start_one_and_says_why_where_it_didnt()
 {
    let opened = opened();
    let conversation = talking(&opened, json!({ "threadId": "t1", "session": null }), true);
    opened.calls.refuse("StartSession", not_found());
    let taken = went(
        &opened,
        conversation.choose(Choice::new("codex", None, None)),
    );
    opened.runtime.run();
    assert_eq!(taken.get(), Some(false));
    assert_eq!(opened.calls.made_of("StartSession")[0]["agentId"], "codex");
    assert!(conversation.error().is_some());

    // The coordinator's waits for what the person says next.
    let waits = support::opened();
    let coordinator = talking(&waits, json!({ "threadId": "t1", "session": null }), false);
    let taken = went(&waits, coordinator.choose(Choice::new("codex", None, None)));
    waits.runtime.run();
    assert_eq!(taken.get(), Some(true));
    assert!(waits.calls.made_of("StartSession").is_empty());
}

#[test]
fn answers_the_agents_question_saying_what_went_wrong_in_words() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.refuse("AnswerQuestion", not_found());
    let said = Rc::new(std::cell::RefCell::new(None));
    let kept = said.clone();
    let answering = conversation.answer_question("a1", Default::default());
    opened
        .scope
        .detach(async move { *kept.borrow_mut() = Some(answering.await) });
    opened.runtime.run();
    assert!(said.borrow().as_ref().is_some_and(|words| words.is_some()));
}

/// A picture by the digest the store keeps it by, and a file by its copy.
fn with_a_picture() -> Outgoing {
    Outgoing {
        sent: vec![sent_of(None, "abc", "shot.png")],
        dictated: true,
        ..Outgoing::default()
    }
}

#[test]
fn a_message_waiting_goes_now_with_what_it_went_with_and_is_put_back_only_where_it_was_taken_back()
{
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.accept("TakeBack");
    opened.calls.accept("Send");
    let unsent = Rc::new(Cell::new(0));
    let telling = || {
        let unsent = unsent.clone();
        move || unsent.set(unsent.get() + 1)
    };
    conversation.send_queued_now("m1", "Now", 2.0, &with_a_picture(), telling());
    assert!(conversation.pending(), "on its way from the press");
    opened.runtime.run();
    let send = &opened.calls.made_of("Send")[0];
    assert_eq!(
        send["images"],
        json!([{ "digest": "abc", "name": "shot.png" }])
    );
    assert_eq!(send["dictated"], true);
    assert_eq!(unsent.get(), 0);

    // Taken back, and not taken again: it goes back in the composer.
    let gone = ErrorCode::NotFound(ErrorCodeNotFound::default());
    opened.calls.refuse("Send", gone.clone());
    conversation.send_queued_now("m2", "Now", 2.0, &with_a_picture(), telling());
    opened.runtime.run();
    assert_eq!(unsent.get(), 1);

    // The agent already had it: it stays where it was, and is never said twice.
    opened.calls.refuse("TakeBack", gone);
    conversation.send_queued_now("m3", "Now", 2.0, &with_a_picture(), telling());
    opened.runtime.run();
    assert_eq!((unsent.get(), opened.calls.made_of("Send").len()), (1, 2));
    assert!(!conversation.withdrawn("m3"));
}

#[test]
fn hands_over_to_another_agent_with_what_goes_with_the_words() {
    let opened = opened();
    let conversation = talking(
        &opened,
        json!({ "threadId": "t1", "session": session(true) }),
        true,
    );
    opened.calls.answer("SwitchAgent", |_| Ok(json!("s2")));
    let accepted = Rc::new(Cell::new(false));
    let told = accepted.clone();
    let outgoing = Outgoing {
        on_accepted: Some(Rc::new(move || told.set(true))),
        ..with_a_picture()
    };
    let choice = Choice::new("codex", Some("large"), None);
    let taken = went(
        &opened,
        conversation.hand_over(&choice, "Go on", 2.0, &outgoing),
    );
    opened.runtime.run();
    assert_eq!((taken.get(), accepted.get()), (Some(true), true));
    let switch = &opened.calls.made_of("SwitchAgent")[0];
    assert_eq!(
        (switch["agentId"].as_str(), switch["body"].as_str()),
        (Some("codex"), Some("Go on"))
    );
    assert_eq!(
        switch["images"],
        json!([{ "digest": "abc", "name": "shot.png" }])
    );
}

/// Shown from the press, and gone with why where the agent that would read it can't start, or the connection closed as it
/// did: nothing was said to it.
#[test]
fn takes_back_what_was_said_to_an_agent_that_couldnt_start() {
    for why in [
        ApiError::coded(not_found(), "gone"),
        ApiError::connection_closed(),
    ] {
        let opened = opened();
        let conversation = talking(&opened, json!({ "threadId": "t1", "session": null }), true);
        let held = || {
            opened
                .workspace
                .synced()
                .store()
                .screens()
                .presses_held()
                .read(&opened.workspace.synced().snapshot())
                .len()
        };
        let start = async move { Err(Failed::of(why)) }.boxed_local();
        let said =
            conversation.say_with("Why?", false, 1.0, &Outgoing::default(), Some(start), None);
        assert_eq!(held(), 1);
        let sent = went(&opened, said);
        opened.runtime.run();
        assert_eq!(sent.get(), Some(false));
        assert_eq!(held(), 0);
        assert!(opened.calls.made_of("Send").is_empty());
        assert!(conversation.error().is_some_and(|why| !why.is_empty()));
    }
}

/// A conversation on `t1`, whose items the store holds, and its head read again as of the workspace's next moment, which
/// the store hasn't heard of yet.
fn ahead_of_its_items() -> (Opened, Conversation<Talk>) {
    let opened = opened();
    let project = opened.fake.add_project("kestrel", Default::default());
    let task = opened
        .fake
        .add_task(&project, "Checkout", Default::default());
    let thread = opened.fake.thread_of(&task);
    opened
        .fake
        .say(&thread, "Why is it slow?", Default::default());
    let items = CollectionKey::Items {
        thread_id: thread.clone(),
    };
    opened.scope.detach(opened.workspace.synced().hold(items));
    // What it holds is gathered a moment before it is read.
    opened.runtime.adjust(100);
    opened.fake.deliver();
    opened.runtime.adjust(100);
    let head = |held: bool, cursor: i64| json!({ "threadId": thread, "session": session(held), "cursor": cursor });
    let now = opened.fake.cursor();
    let conversation = talking(&opened, head(false, now), true);
    assert!(!on(&conversation), "the first shows at once");
    opened.fake.say(&thread, "And refunds?", Default::default());
    let next = head(true, opened.fake.cursor());
    opened.calls.answer("GetThread", move |_| Ok(next.clone()));
    opened.scope.detach(conversation.read_head());
    opened.runtime.run();
    (opened, conversation)
}

/// Whether the head shown has a session held.
fn on(conversation: &Conversation<Talk>) -> bool {
    conversation.session().is_some_and(|session| session.held)
}

#[test]
fn a_head_read_again_shows_once_the_store_has_its_items_as_of_then() {
    let (opened, conversation) = ahead_of_its_items();
    assert!(!on(&conversation), "it waits for the items");
    let told = opened.told.get();
    opened.fake.deliver();
    opened.runtime.run();
    assert!(on(&conversation));
    assert!(opened.told.get() > told, "it is drawn again");
}

#[test]
fn a_head_whose_items_never_come_shows_after_a_while() {
    let (opened, conversation) = ahead_of_its_items();
    assert!(!on(&conversation));
    opened.runtime.adjust(2_000);
    opened.runtime.run();
    assert!(on(&conversation));
}
