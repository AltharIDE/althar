//! `tests/renderer/shared/thread/threadItems.test.ts`: a thread's items as the window holds them: the person's own sends
//! and what waits its turn, a small change's card, which comes with the head, and a tool call as a turn draws it.

mod thread_fixtures;

use std::borrow::Cow;

use althar_contract::{ThreadItem, UserMessageItemInputState};
use althar_window::shared::calls::is_finished;
use althar_window::shared::items::model::{Message, Sendings, id_of, user_message, with_heads_own};
use althar_window::shared::tasks::waiting::Reviewing;
use althar_window::shared::thread::blocks::{Block, ThreadSource, TurnBlock, blocks_of};
use althar_window::shared::thread::parts::Part;
use indexmap::IndexMap;
use serde_json::json;
use thread_fixtures::*;

fn turn_of(thread: &[ThreadItem]) -> TurnBlock {
    let source = ThreadSource {
        items: thread,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    };
    blocks_of(&source, &IndexMap::new(), &|_| "just now".to_owned(), NOW)
        .into_iter()
        .find_map(|block| match block {
            Block::Turn(turn) => Some(*turn),
            _ => None,
        })
        .expect("a turn")
}

fn queued() -> serde_json::Value {
    json!({ "state": "queued", "interrupting": false })
}

#[test]
fn what_the_person_sent_keeps_one_motion_identity_when_a_stale_prediction_is_corrected_into_the_queue_then_delivered()
 {
    let mut sendings = Sendings::default();
    let (_, sent) = sendings.sending(
        &[],
        &Message {
            text: "Next".to_owned(),
            ..Message::default()
        },
        NOW,
    );
    let copy = sent[0].clone();
    let stored = you_with("Next", queued());
    let merged = sendings.merge_items(&sent, std::slice::from_ref(&stored));
    assert_eq!(merged.len(), 1);
    assert_eq!(
        sendings.queued_of(&merged, true, false)[0].r#move,
        sendings.message_move(&copy)
    );
    let delivered = with(
        &stored,
        json!({ "input": { "state": "delivered", "interrupting": false } }),
    );
    let last = sendings.merge_items(&merged, std::slice::from_ref(&delivered));
    assert_eq!(last.len(), 1);
    assert_eq!(
        sendings.message_move(&delivered),
        sendings.message_move(&copy)
    );
}

#[test]
fn what_the_person_sent_keeps_that_some_of_a_messages_words_were_dictated_on_its_copy_and_in_the_queue()
 {
    let mut sendings = Sendings::default();
    let (_, sent) = sendings.sending(
        &[says("Ready.")],
        &Message {
            text: "Use the helper".to_owned(),
            queued: true,
            dictated: true,
            ..Message::default()
        },
        NOW,
    );
    let copy = sent.last().unwrap();
    let input = user_message(copy)
        .and_then(|message| message.input.clone())
        .unwrap();
    assert_eq!(input.state, UserMessageItemInputState::Queued);
    assert!(!input.interrupting);
    assert_eq!(input.dictated, Some(true));
    // The optimistic copy and the stored item both keep that the words were dictated.
    let waited = you_with(
        "Use the helper",
        json!({ "state": "queued", "interrupting": false, "dictated": true }),
    );
    let in_queue = sendings.queued_of(std::slice::from_ref(&waited), true, false);
    assert_eq!(in_queue.len(), 1);
    let first = &in_queue[0];
    assert_eq!(first.id, id_of(&waited));
    assert_eq!(first.r#move, format!("message:{}", id_of(&waited)));
    assert_eq!(first.text, "Use the helper");
    assert!(first.pictures.is_empty() && first.files.is_empty());
    assert!(first.dictated);
    // Typed, it says nothing of it.
    let typed = you_with("Typed", queued());
    assert!(!sendings.queued_of(&[typed], true, false)[0].dictated);
}

#[test]
fn what_the_person_sent_leaves_the_thread_as_it_is_when_a_send_that_failed_has_no_copy_to_take_away()
 {
    let thread = vec![you("Add a retry"), says("On it.")];
    assert_eq!(
        Sendings::default().unsent(&thread, "sending:gone", "Something else"),
        thread
    );
}

#[test]
fn a_task_finished_waiting_in_needs_you_counts_a_plain_task_that_is_ready_and_a_review_only_once_its_review_was_answered()
 {
    assert!(is_finished("plain", "ready", None));
    assert!(!is_finished("plain", "running", None));
    let reviewing = |waiting| {
        Some(Reviewing {
            posted: true,
            waiting: Some(waiting),
            drafted: None,
        })
    };
    assert!(is_finished("review", "ready", reviewing(false)));
    // Its draft still waits to be posted.
    assert!(!is_finished("review", "ready", reviewing(true)));
    assert!(!is_finished("review", "ready", None));
    assert!(!is_finished("change", "ready", None));
}

#[test]
fn a_tool_call_in_a_turn_shows_a_command_as_it_reads_at_a_glance_where_it_was_said_shorter() {
    let long = "cd /w/kestrel && bun install --frozen-lockfile && bun run test -- --reporter=dot";
    let turn = turn_of(&[
        you("Test it"),
        tool(
            json!({ "title": long, "toolKind": "execute", "command": long, "label": "bun run test" }),
        ),
    ]);
    let call = turn
        .parts
        .iter()
        .find_map(Part::as_tool)
        .expect("a tool call");
    assert_eq!(call.command.as_deref(), Some(long));
    assert_eq!(call.label.as_deref(), Some("bun run test"));
}

#[test]
fn a_tool_call_in_a_turn_leaves_out_a_tool_call_that_asks_the_person_something_its_question_stands_in_its_place()
 {
    let turn = turn_of(&[
        you("Pick one"),
        tool(json!({ "title": "AskUserQuestion", "toolKind": "other", "asks": true })),
        says("I asked which database."),
    ]);
    assert_eq!(
        turn.parts.iter().map(Part::kind).collect::<Vec<_>>(),
        ["message"]
    );
}

/// Its card as the read makes it from its task, with the head: the store, which holds the thread's items, never has it.
fn small_card(what: &str) -> ThreadItem {
    from_json(json!({
        "id": "small-change:t1", "sequence": 0, "agentId": null, "createdAt": "2026-11-06T14:03:00.000Z",
        "kind": "small_change",
        "content": {
            "taskId": "t1", "threadId": "th1", "slug": "the-run-menu-says-strat", "title": "The Run menu says Strat",
            "lead": { "agentId": "claude-code", "model": "sonnet" }, "skips": [],
            "steps": [{ "key": "changed", "what": what, "at": null, "done": false }],
            "change": null, "reviewer": null,
        },
    }))
}

#[test]
fn a_small_changes_card_is_the_heads_as_a_head_read_again_has_it_over_the_items_the_window_holds_and_goes_where_the_head_has_none()
 {
    let mut sendings = Sendings::default();
    let held = vec![
        small_card("Changing the code"),
        you("Fix the typo"),
        says("On it."),
    ];
    let now = with_heads_own(&mut sendings, &held, &[small_card("Changed 1 line")]);
    assert_eq!(
        now.iter().map(id_of).collect::<Vec<_>>(),
        held.iter().map(id_of).collect::<Vec<_>>()
    );
    let ThreadItem::SmallChangeItem(card) = &now[0] else {
        panic!("a small change")
    };
    assert_eq!(card.content.steps[0].what, "Changed 1 line");
    let without = with_heads_own(&mut sendings, &held, &[]);
    assert_eq!(
        without
            .iter()
            .map(|item| matches!(item, ThreadItem::UserMessageItem(_)))
            .collect::<Vec<_>>(),
        [true, false]
    );
    // A thread with none, as most are, is the same thread.
    let plain = held[1..].to_vec();
    let same = with_heads_own(&mut sendings, &plain, &[]);
    assert_eq!(same, plain);
    // Not a copy of it: a long thread's would be made in each frame.
    assert!(matches!(same, Cow::Borrowed(_)));
}
