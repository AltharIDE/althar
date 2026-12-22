//! The tests of `shared/items/items.ts`, which the renderer keeps in `tests/renderer/shared/shared.test.ts`: reads that
//! come back out of order, what the person sends, and the composer queue.

mod thread_fixtures;

use std::cell::RefCell;
use std::rc::Rc;

use althar_window::shared::items::model::{
    Accepting, Message, NewestReads, Queued, Sendings, Session, id_of, is_sending,
    reading_locally_of, reading_now, user_message, waiting,
};
use serde_json::json;
use thread_fixtures::*;

type Kept = Rc<RefCell<Vec<String>>>;

fn push(kept: &Kept) -> impl FnOnce(&mut NewestReads, String) + 'static + use<> {
    let kept = kept.clone();
    move |_, value| kept.borrow_mut().push(value)
}

#[test]
fn reads_that_come_back_out_of_order_publishes_a_head_with_only_the_newest_of_its_buffered_item_reads()
 {
    let mut newest = NewestReads::new(Some("head"));
    let kept: Kept = Kept::default();
    let reading = newest.begin("head");
    let old = newest.begin("item");
    newest.landed(&old, "old".to_owned(), push(&kept));
    let new = newest.begin("item");
    newest.landed(&new, "new".to_owned(), push(&kept));
    assert_eq!(*kept.borrow(), Vec::<String>::new());
    newest.landed(&reading, "head".to_owned(), push(&kept));
    assert_eq!(*kept.borrow(), ["head", "new"]);
}

#[test]
fn reads_that_come_back_out_of_order_keeps_items_buffered_when_a_head_needs_a_new_whole_conversation_or_a_read_fails()
 {
    let mut newest = NewestReads::new(Some("head"));
    let kept: Kept = Kept::default();
    let fresh: Rc<RefCell<Option<althar_window::shared::items::model::Read>>> = Rc::default();
    let reading = newest.begin("head");
    let item = newest.begin("item");
    newest.landed(&item, "item".to_owned(), push(&kept));
    // The head's answer starts a whole new head read from what it keeps.
    let started = fresh.clone();
    newest.landed(&reading, "rewritten".to_owned(), move |reads, _| {
        *started.borrow_mut() = Some(reads.begin("head"));
    });
    assert!(fresh.borrow().is_some());
    assert_eq!(*kept.borrow(), Vec::<String>::new());
    // The fresh read fails: nothing lands for it, and the held items stay held.
    assert_eq!(*kept.borrow(), Vec::<String>::new());
    let reconnected = newest.begin("head");
    newest.landed(&reconnected, "reconnected".to_owned(), push(&kept));
    assert_eq!(*kept.borrow(), ["reconnected", "item"]);
}

#[test]
fn reads_that_come_back_out_of_order_keep_only_the_newest_answer_for_each_thing_read() {
    let mut newest = NewestReads::new(None);
    let kept: Kept = Kept::default();
    let first = newest.begin("card");
    // A later read of the same card answers first; one of another thing is its own.
    let later = newest.begin("card");
    newest.landed(&later, "ready".to_owned(), push(&kept));
    let head = newest.begin("head");
    newest.landed(&head, "head".to_owned(), push(&kept));
    newest.landed(&first, "running".to_owned(), push(&kept));
    assert_eq!(*kept.borrow(), ["ready", "head"]);
}

type Many = Rc<RefCell<Vec<Vec<(String, String)>>>>;

fn keep_many(
    kept: &Many,
) -> impl FnOnce(&mut NewestReads, Vec<(String, String)>) + 'static + use<> {
    let kept = kept.clone();
    move |_, values| kept.borrow_mut().push(values)
}

fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn reads_that_come_back_out_of_order_keeps_from_one_read_of_several_things_at_once_those_no_read_began_after_behind_a_head_under_way_with_it()
 {
    let mut newest = NewestReads::new(Some("head"));
    let kept: Many = Many::default();
    let together = newest.begin_many(&["a", "b", "c"]);
    // A later read of b alone answers first.
    let alone = newest.begin_many(&["b"]);
    newest.landed_many(&alone, pairs(&[("b", "b2")]), keep_many(&kept));
    newest.landed_many(
        &together,
        pairs(&[("a", "a1"), ("b", "b1"), ("c", "c1")]),
        keep_many(&kept),
    );
    // One keep for what the first read still says: never the b the later one replaced.
    assert_eq!(
        *kept.borrow(),
        [pairs(&[("b", "b2")]), pairs(&[("a", "a1"), ("c", "c1")])]
    );
    // Wholly overtaken, it keeps nothing.
    let late = newest.begin_many(&["a"]);
    let overtaking = newest.begin_many(&["a"]);
    newest.landed_many(&overtaking, pairs(&[("a", "a3")]), keep_many(&kept));
    newest.landed_many(&late, pairs(&[("a", "a2")]), keep_many(&kept));
    assert_eq!(kept.borrow().last(), Some(&pairs(&[("a", "a3")])));
    assert_eq!(kept.borrow().len(), 3);
    // Behind a head under way, it waits, and shows with it.
    let heads: Kept = Kept::default();
    let head = newest.begin("head");
    let d = newest.begin_many(&["d"]);
    newest.landed_many(&d, pairs(&[("d", "d1")]), keep_many(&kept));
    assert_eq!(kept.borrow().len(), 3);
    newest.landed(&head, "head".to_owned(), push(&heads));
    assert_eq!(*heads.borrow(), ["head"]);
    assert_eq!(kept.borrow().last(), Some(&pairs(&[("d", "d1")])));
    // A read that fails says so: the caller says it, and nothing is kept.
}

fn held(sequence: u64) -> althar_contract::ThreadItem {
    with(
        &you("Add a retry"),
        json!({ "id": "already-held", "sequence": sequence }),
    )
}

fn message(text: &str, queued: bool, interrupting: bool) -> Message {
    Message {
        text: text.into(),
        queued,
        interrupting,
        ..Default::default()
    }
}

#[allow(dead_code)]
fn texts(items: &[althar_contract::ThreadItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| user_message(item).map(|said| said.content.text.clone()))
        .collect()
}

#[test]
fn what_the_person_sends_shows_at_once_as_the_windows_copy_after_what_is_there_until_the_stores_copy_of_it_arrives_or_the_send_fails()
 {
    let mut sendings = Sendings::default();
    let held = vec![held(4)];
    let (first_id, first_items) =
        sendings.sending(&held, &message("Use the helper", false, false), NOW);
    assert!(is_sending(&first_id));
    let last = user_message(first_items.last().unwrap()).unwrap();
    assert_eq!(
        (last.sequence.get(), last.content.text.as_str()),
        (4.5, "Use the helper")
    );
    assert_eq!(last.input.as_ref().unwrap().state.as_str(), "delivered");
    // Behind a turn running it waits its turn, or interrupts it.
    let (second_id, second_items) =
        sendings.sending(&first_items, &message("Stop", true, true), NOW);
    let input = user_message(second_items.last().unwrap())
        .unwrap()
        .input
        .clone()
        .unwrap();
    assert_eq!((input.state.as_str(), input.interrupting), ("queued", true));
    // The store's copy takes the place of the window's, by its words; another message leaves it.
    let stored = with(&you("Use the helper"), json!({ "id": "i5", "sequence": 5 }));
    let other = with(&you("Something else"), json!({ "id": "i6", "sequence": 6 }));
    let merged = sendings.merge_items(&second_items, &[stored, other]);
    assert_eq!(
        merged
            .iter()
            .map(|item| id_of(item).to_owned())
            .collect::<Vec<_>>(),
        ["already-held", &second_id, "i5", "i6"]
    );
    assert!(!merged.iter().any(|item| id_of(item) == first_id));
    // A send that failed takes its copy with it.
    assert!(
        !sendings
            .unsent(&merged, &second_id, "Stop")
            .iter()
            .any(|item| id_of(item) == second_id)
    );
}

#[test]
fn what_the_person_sends_never_asks_althar_for_a_copy_and_keeps_copies_straight_when_two_say_the_same()
 {
    let mut sendings = Sendings::default();
    let (_, queued) = sendings.sending(&[held(4)], &message("Retry", true, false), NOW);
    assert!(waiting(&queued).is_empty());
    // Two the same: the store's copy of the second arrives first, then the first fails; one copy of each stays shown,
    // and no more.
    let (one_id, one) = sendings.sending(&queued, &message("Again", false, false), NOW);
    let (_, two) = sendings.sending(&one, &message("Again", false, false), NOW);
    let stored = sendings.merge_items(
        &two,
        &[with(&you("Again"), json!({ "id": "i9", "sequence": 9 }))],
    );
    let left = sendings.unsent(&stored, &one_id, "Again");
    let again: Vec<String> = left
        .iter()
        .filter(|item| user_message(item).is_some_and(|said| said.content.text == "Again"))
        .map(|item| id_of(item).to_owned())
        .collect();
    assert_eq!(again, ["i9"]);
    // An older page read in doesn't take the place of what is on its way.
    let older = sendings.merge_items(
        &two,
        &[with(&you("Again"), json!({ "id": "i1", "sequence": 1 }))],
    );
    assert!(older.iter().any(|item| id_of(item) == one_id));
}

fn queued_text(queued: &[Queued]) -> Vec<&str> {
    queued.iter().map(|one| one.text.as_str()).collect()
}

#[test]
fn the_composer_queue_shows_what_the_person_is_sending_in_the_queue_with_what_waited_before_it() {
    let mut sendings = Sendings::default();
    let (_, on_its_way) = sendings.sending(
        &[with(&you("Add a retry"), json!({ "sequence": 4 }))],
        &message("Retry", true, false),
        NOW,
    );
    assert_eq!(
        queued_text(&sendings.queued_of(&on_its_way, true, false)),
        ["Retry"]
    );
    let waited = with(
        &you("Also this"),
        json!({ "id": "i5", "sequence": 5, "input": { "state": "queued", "interrupting": false } }),
    );
    let mut all = on_its_way.clone();
    all.push(waited);
    assert_eq!(
        queued_text(&sendings.queued_of(&all, true, false)),
        ["Retry", "Also this"]
    );
    assert!(sendings.queued_of(&all, false, false).is_empty());
}

fn session(turn_running: bool) -> Option<Session<'static>> {
    Some(Session {
        turn_running,
        held: false,
        state: "",
    })
}

#[test]
fn the_composer_queue_shows_behind_a_turn_running_or_with_no_agent_to_take_what_waits_including_while_the_person_is_sending_behind_a_running_turn()
 {
    let sendings = Sendings::default();
    let shown =
        |session, sending, accepting| sendings.queue_shown(session, sending, accepting, &[]);
    assert!(shown(session(true), false, None));
    assert!(!shown(session(false), false, None));
    assert!(shown(None, false, None));
    assert!(!shown(None, true, None));
    // Sending behind a running turn never puts the message in the thread.
    assert!(shown(session(true), true, None));
    // The runtime's accepting is enough, even when the cached turnRunning is stale.
    assert!(shown(session(false), true, Some(Accepting::Queued)));
    assert!(!shown(session(false), true, Some(Accepting::Now)));
}

#[test]
fn the_composer_queue_has_what_waits_read_now_while_the_person_sends_or_the_agent_holds_the_thread_or_starts_but_not_behind_a_turn_or_a_wait()
 {
    let idle = Session {
        turn_running: false,
        held: true,
        state: "active",
    };
    assert!(reading_now(Some(idle), false, false, None));
    assert!(reading_now(
        Some(Session {
            held: false,
            state: "starting",
            ..idle
        }),
        false,
        false,
        None
    ));
    // The person's own send on its way starts an agent that isn't there, or one Althar no longer holds.
    assert!(reading_now(None, true, false, None));
    assert!(reading_now(
        Some(Session {
            held: false,
            ..idle
        }),
        true,
        false,
        None
    ));
    assert!(!reading_now(None, false, false, None));
    assert!(!reading_now(
        Some(Session {
            held: false,
            ..idle
        }),
        false,
        false,
        None
    ));
    // Behind a turn running it waits its turn; and where the task waits for a place, or its agent's usage, it waits too.
    assert!(!reading_now(
        Some(Session {
            turn_running: true,
            ..idle
        }),
        true,
        false,
        None
    ));
    assert!(!reading_now(Some(idle), true, true, None));
}

/// A press shows what was said by its command's id, and the store's message of it comes by an id of its own.
#[test]
fn a_message_of_a_press_keeps_its_identity_and_is_being_read_until_a_session_claims_it_or_none_comes()
 {
    let said = |id: &str, input: serde_json::Value| -> althar_contract::ThreadItem {
        serde_json::from_value(json!({
            "id": id, "kind": "user_message", "sequence": 3, "agentId": null,
            "createdAt": "2026-06-10T10:00:00.000Z",
            "content": { "text": "Why does it wait?", "links": [], "pictures": [], "files": [] },
            "input": input,
        }))
        .unwrap_or_else(|failed| panic!("a message: {failed}"))
    };
    let mut sendings = Sendings::default();
    let copy = said(
        "cmd-1",
        json!({ "state": "delivered", "interrupting": false }),
    );
    let waits = said("m-9", json!({ "state": "queued", "interrupting": false }));
    let now = [held(1), waits.clone()];
    sendings.followed(&[held(1), copy], &now);
    assert_eq!(sendings.message_move(&waits), "message:cmd-1");
    // No session yet, and the runtime takes it now: it shows as being read, never as queued.
    let accepting = Some(Accepting::Now);
    let queued = |sendings: &Sendings| {
        let shown = sendings.queue_shown(None, true, accepting, &now);
        sendings.queued_of(&now, shown, reading_locally_of(None, accepting, false))
    };
    assert_eq!(queued_text(&queued(&sendings)), Vec::<&str>::new());
    // None came: it waits in the queue, moved by the same.
    sendings.release(&["message:cmd-1".to_owned()]);
    let waiting = queued(&sendings);
    assert_eq!(queued_text(&waiting), ["Why does it wait?"]);
    assert_eq!(waiting[0].r#move, "message:cmd-1");
}
