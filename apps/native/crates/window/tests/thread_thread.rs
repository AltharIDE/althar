//! `tests/renderer/shared/thread/thread.test.ts`: a thread's items as the blocks the kit draws.
//!
//! Not ported: what two tests check of `mergingIn` (`tells pull requests apart by their address…`, `has nothing on its
//! way for a card left with nothing on it…`, and the pill's groups in the first three of `merges on their way`): that
//! is `shared/merges`, the merges' area. Of the two cases that say a notice in the pseudo locale (`says a notice in the
//! language in use…` and the last line of `names one, or says how many…`) the sentences are checked here in English:
//! the native words have no pseudo locale.

mod thread_fixtures;

use indexmap::IndexMap;

use althar_contract::ThreadItem;
use althar_window::shared::items::model::{Accepting, Message, Sendings, Session};
use althar_window::shared::thread::blocks::{
    Block, Delivery, Streaming, ThreadSource, TurnBlock, blocks_of, held_by_failed,
};
use althar_window::shared::thread::model::{
    PlanState, Streamed, StreamedKind, ToolKind, ToolState, declined_words, plan_state_of,
    target_of, tool_kind_of, tool_state_of, verb_for, verbs,
};
use althar_window::shared::thread::parts::{Part, ToolPart, notice_words};
use serde_json::{Value, json};
use thread_fixtures::*;

fn at(_: &str) -> String {
    "just now".to_owned()
}

/// A thread's items, with its agent idle, in the fixtures' worktree.
fn source(thread: &[ThreadItem], turn_running: bool) -> ThreadSource<'_> {
    ThreadSource {
        items: thread,
        turn_running,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    }
}

fn no_streaming() -> Streaming {
    IndexMap::new()
}

fn blocks(source: &ThreadSource) -> Vec<Block> {
    blocks_of(source, &no_streaming(), &at, NOW)
}

fn blocks_at(source: &ThreadSource, now: &str) -> Vec<Block> {
    blocks_of(source, &no_streaming(), &at, now)
}

fn turn(block: &Block) -> &TurnBlock {
    block.as_turn().expect("a turn")
}

fn kinds(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .map(|block| match block {
            Block::Turn(turn) if turn.live => "turn, live".to_owned(),
            other => other.kind().to_owned(),
        })
        .collect()
}

fn part_kinds(parts: &[Part]) -> Vec<&'static str> {
    parts.iter().map(Part::kind).collect()
}

fn streamed(kind: StreamedKind, agent: &str, text: &str, at: &str) -> Streamed {
    Streamed {
        kind,
        agent_id: agent.to_owned(),
        text: text.to_owned(),
        sequence: 1.0,
        at: at.to_owned(),
    }
}

fn queued(interrupting: bool) -> Value {
    json!({ "state": "queued", "interrupting": interrupting })
}

#[test]
fn an_automations_card_in_a_thread_stands_as_a_block_of_its_own_between_turns_by_its_item() {
    let card = automation(json!({}), "ia1");
    let thread = [says("Here it is."), card, says("Turn it on when you like.")];
    let shown = blocks(&source(&thread, false));
    assert_eq!(kinds(&shown), ["turn", "automation", "turn"]);
    let Block::Automation { id, automation } = &shown[1] else {
        panic!("an automation")
    };
    assert_eq!(id, "ia1");
    assert_eq!(automation.automation_id, "auto1");
    assert_eq!(automation.state.as_str(), "proposed");
}

#[test]
fn a_thread_as_blocks_starts_a_fresh_turn_clock_after_two_idle_days_before_its_first_words_arrive()
{
    let old = with(
        &says_as("Earlier answer", "codex"),
        json!({ "createdAt": "2026-10-01T08:00:00.000Z" }),
    );
    let thread = [old];
    let started = ThreadSource {
        turn_started: Some("2026-10-03T10:20:00.000Z"),
        ..source(&thread, true)
    };
    let shown = blocks_at(&started, "2026-10-03T10:20:20.000Z");
    assert!(!turn(&shown[0]).live);
    assert_eq!(turn(&shown[0]).took, "0s");
    let Block::Waiting(waiting) = &shown[1] else {
        panic!("waiting")
    };
    assert_eq!(waiting.took.as_deref(), Some("20s"));
    let heard = IndexMap::from([(
        "new".to_owned(),
        streamed(
            StreamedKind::AgentThought,
            "codex",
            "Starting now",
            "2026-10-03T10:20:01.000Z",
        ),
    )]);
    let heard = blocks_of(&started, &heard, &at, "2026-10-03T10:20:20.000Z");
    assert!(!turn(&heard[0]).live);
    assert!(turn(&heard[1]).live);
    assert_eq!(turn(&heard[1]).took, "19s");
}

#[test]
fn a_thread_as_blocks_separates_deliveries_and_model_changes_from_the_same_agent_instead_of_counting_the_idle_gap_as_work()
 {
    let old = with(
        &says_as("Earlier answer", "codex"),
        json!({ "id": "old", "turn": "before", "model": "gpt-6.1-terra", "createdAt": "2026-10-01T08:00:00.000Z" }),
    );
    let thought = with(
        &thinks_as("New work", "codex"),
        json!({ "id": "new-thought", "turn": "after", "model": "gpt-6.1-sol", "createdAt": "2026-10-03T10:20:00.000Z" }),
    );
    let answer = with(
        &says_as("New answer", "codex"),
        json!({ "id": "new-answer", "turn": "after", "model": "gpt-6.1-sol", "createdAt": "2026-10-03T10:20:20.000Z" }),
    );
    let thread = [old, thought, answer];
    let shown = blocks(&source(&thread, false));
    assert_eq!(shown.len(), 2);
    assert_eq!(turn(&shown[0]).model.as_deref(), Some("gpt-6.1-terra"));
    assert_eq!(turn(&shown[1]).model.as_deref(), Some("gpt-6.1-sol"));
    assert_eq!(turn(&shown[1]).took, "20s");
}

#[test]
fn a_thread_as_blocks_groups_what_one_agent_does_in_a_row_into_one_turn_and_marks_changes_of_scene()
{
    let thread = [
        you("Add a retry"),
        thinks("Where is the call?"),
        tool(json!({ "locations": [{ "path": "/w/kestrel/src/checkout.ts" }] })),
        says("Found it."),
        notice(
            json!({ "source": "runtime", "title": "Codex takes over." }),
            None,
        ),
        says_as("Carrying on.", "codex"),
        plan_as(
            &[
                ("Write the test", "completed"),
                ("Add the retry", "in_progress"),
                ("Ship", "pending"),
            ],
            "codex",
        ),
        notice(
            json!({ "severity": "warning", "title": "Context is filling up", "description": "Half left." }),
            Some("codex"),
        ),
        notice(
            json!({ "severity": "error", "title": "Rate limited" }),
            Some("codex"),
        ),
        notice(
            json!({ "source": "runtime", "severity": "warning", "title": "Althar restarted.", "description": "The lead stopped with it." }),
            None,
        ),
    ];
    let shown = blocks(&source(&thread, false));
    // The restart an earlier version noted isn't shown.
    assert_eq!(kinds(&shown), ["you", "turn", "divider", "turn"]);
    let Block::You(you) = &shown[0] else {
        panic!("you")
    };
    assert_eq!(
        (you.text.as_str(), you.delivery, you.at.as_str()),
        ("Add a retry", Delivery::Delivered, "just now")
    );
    let (first, second) = (turn(&shown[1]), turn(&shown[3]));
    assert_eq!(part_kinds(&first.parts), ["thought", "tool", "message"]);
    let read = first.parts[1].as_tool().unwrap();
    assert_eq!(
        (
            read.tool_kind,
            read.verb.as_str(),
            read.target.as_str(),
            read.state
        ),
        (ToolKind::Read, "Read", "src/checkout.ts", ToolState::Done)
    );
    let Block::Divider(divider) = &shown[2] else {
        panic!("a divider")
    };
    assert_eq!(divider.text, "Codex takes over.");
    let said: Vec<String> = second
        .parts
        .iter()
        .map(|part| match part {
            Part::Notice(notice) => format!("{}:{}", notice.tone.as_str(), notice.text),
            other => other.kind().to_owned(),
        })
        .collect();
    assert_eq!(
        said,
        [
            "message",
            "plan",
            "warning:Context is filling up Half left.",
            "error:Rate limited"
        ]
    );
    let Part::Plan { steps, .. } = &second.parts[1] else {
        panic!("a plan")
    };
    let steps: Vec<_> = steps
        .iter()
        .map(|step| (step.label.as_str(), step.state))
        .collect();
    assert_eq!(
        steps,
        [
            ("Write the test", PlanState::Done),
            ("Add the retry", PlanState::Queued),
            ("Ship", PlanState::Queued)
        ]
    );
}

#[test]
fn a_thread_as_blocks_shows_text_still_streaming_in_place_of_what_the_store_has_until_the_store_catches_up()
 {
    let message = says("Hel");
    let thread = [message.clone()];
    let id = althar_window::shared::items::model::id_of(&message).to_owned();
    let shown = |text: &str| {
        let live = IndexMap::from([(
            id.clone(),
            streamed(
                StreamedKind::AgentMessage,
                "claude-code",
                text,
                "2026-09-30T12:00:00.000Z",
            ),
        )]);
        let blocks = blocks_of(&source(&thread, false), &live, &at, NOW);
        match &turn(&blocks[0]).parts[0] {
            Part::Message(message) => Some(message.text.clone()),
            _ => None,
        }
    };
    assert_eq!(shown("Hello").as_deref(), Some("Hello"));
    assert_eq!(shown("H").as_deref(), Some("Hel"));
}

#[test]
fn a_thread_as_blocks_shows_a_message_from_its_first_words_before_the_window_has_read_it_under_the_agent_writing_it()
 {
    let thread = [you("Go"), says("Looking.")];
    let streaming = IndexMap::from([
        (
            "unread".to_owned(),
            streamed(
                StreamedKind::AgentMessage,
                "claude-code",
                "Found the call",
                "2026-09-30T12:00:00.000Z",
            ),
        ),
        (
            "thinking".to_owned(),
            streamed(
                StreamedKind::AgentThought,
                "codex",
                "Hmm",
                "2026-09-30T12:00:01.000Z",
            ),
        ),
    ]);
    let shown = blocks_of(&source(&thread, true), &streaming, &at, NOW);
    let shape: Vec<String> = shown
        .iter()
        .map(|block| match block {
            Block::Turn(turn) => format!(
                "{}:{}",
                turn.agent_id.as_deref().unwrap_or(""),
                part_kinds(&turn.parts).join(",")
            ),
            other => other.kind().to_owned(),
        })
        .collect();
    assert_eq!(
        shape,
        ["you", "claude-code:message,message", "codex:thought"]
    );
}

#[test]
fn a_thread_as_blocks_says_where_a_message_stands_with_the_lead_and_leaves_what_waits_behind_a_running_turn_to_the_composer()
 {
    let thread = [
        you_with("next", queued(false)),
        you_with("now", queued(true)),
        you_with(
            "dropped",
            json!({ "state": "withdrawn", "interrupting": false }),
        ),
        you_with("old", Value::Null),
    ];
    let shown = |turn_running: bool, queue: Option<bool>| {
        let source = ThreadSource {
            queue,
            ..source(&thread, turn_running)
        };
        blocks(&source)
            .iter()
            .filter_map(|block| match block {
                Block::You(you) => Some((you.text.clone(), you.delivery)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let said = |text: &str, delivery| (text.to_owned(), delivery);
    assert_eq!(
        shown(false, None),
        [
            said("next", Delivery::Queued),
            said("now", Delivery::Interrupting),
            said("old", Delivery::Delivered)
        ]
    );
    assert_eq!(
        shown(true, None),
        [
            said("now", Delivery::Interrupting),
            said("old", Delivery::Delivered)
        ]
    );
    // With no agent to take it, what waits is in the queue too.
    assert_eq!(shown(false, Some(true)), shown(true, None));
}

#[test]
fn a_thread_as_blocks_keeps_an_idle_send_in_the_thread_through_acceptance_claim_and_delivery_while_later_sends_wait()
 {
    let mut sendings = Sendings::default();
    let (sent_id, sent_items) = sendings.sending(
        &[],
        &Message {
            text: "Hello".to_owned(),
            queued: false,
            interrupting: false,
            ..Message::default()
        },
        NOW,
    );
    let optimistic = sent_items[0].clone();
    let stored = with(
        &you_with("Hello", queued(false)),
        json!({ "id": "stored", "sequence": 1 }),
    );
    let claimed = with(
        &stored,
        json!({ "input": { "state": "queued", "interrupting": false, "claimed": true } }),
    );
    let delivered = with(
        &stored,
        json!({ "input": { "state": "delivered", "interrupting": false } }),
    );
    let starting = Session {
        turn_running: false,
        held: false,
        state: "starting",
    };
    let active = Session {
        turn_running: true,
        held: true,
        state: "active",
    };
    let states = [
        (optimistic, None, true, Accepting::Now),
        (stored.clone(), None, false, Accepting::Now),
        (stored.clone(), Some(starting), false, Accepting::Now),
        (claimed.clone(), Some(active), false, Accepting::Queued),
        (delivered, Some(active), false, Accepting::Queued),
    ];
    sendings.merge_items(&sent_items, std::slice::from_ref(&stored));
    for (item, session, sending, accepting) in states {
        let queue = sendings.queue_shown(
            session,
            sending,
            Some(accepting),
            std::slice::from_ref(&item),
        );
        let reading = althar_window::shared::items::model::reading_now(
            session,
            sending,
            false,
            Some(accepting),
        );
        let reading_locally = althar_window::shared::items::model::reading_locally_of(
            session,
            Some(accepting),
            false,
        );
        assert!(
            sendings
                .queued_of(std::slice::from_ref(&item), queue, reading_locally)
                .is_empty()
        );
        let thread = [item];
        let source = ThreadSource {
            queue: Some(queue),
            reading,
            reading_locally,
            sendings: Some(&sendings),
            ..source(&thread, session.is_some_and(|session| session.turn_running))
        };
        assert!(blocks(&source).iter().any(|block| matches!(
            block,
            Block::You(you) if you.text == "Hello" && you.delivery == Delivery::Delivered
        )));
    }
    let waiting = you_with("Later", queued(false));
    let later: Vec<String> = sendings
        .queued_of(&[claimed, waiting.clone()], true, false)
        .into_iter()
        .map(|item| item.text)
        .collect();
    assert_eq!(later, ["Later"]);
    assert!(sendings.queue_shown(None, false, Some(Accepting::Queued), &[]));
    assert!(!althar_window::shared::items::model::reading_now(
        None,
        false,
        true,
        Some(Accepting::Now)
    ));
    let locally = althar_window::shared::items::model::reading_locally_of;
    assert!(!locally(None, Some(Accepting::Now), true));
    assert!(!locally(None, Some(Accepting::Queued), false));
    assert!(!locally(
        Some(Session {
            turn_running: false,
            ..Session::default()
        }),
        Some(Accepting::Now),
        false
    ));
    assert_eq!(sendings.queued_of(&[waiting], true, true).len(), 1);
    sendings.release_sending(&sent_id);
    assert_eq!(
        sendings
            .queued_of(std::slice::from_ref(&stored), true, true)
            .len(),
        1
    );
    assert!(sendings.queue_shown(None, true, Some(Accepting::Now), &[stored]));
}

#[test]
fn a_thread_as_blocks_runs_a_plan_step_and_a_tool_call_only_while_their_turn_does() {
    let running = [
        plan(&[("Test", "in_progress")]),
        tool(json!({ "status": "in_progress" })),
    ];
    let shown = blocks(&source(&running, true));
    let parts = &turn(&shown[0]).parts;
    let Part::Plan { steps, .. } = &parts[0] else {
        panic!("a plan")
    };
    assert_eq!(steps[0].state, PlanState::Running);
    let call = parts[1].as_tool().unwrap();
    assert_eq!(
        (call.verb.as_str(), call.state),
        ("Reading", ToolState::Running)
    );
    let stopped = blocks(&source(&running, false));
    let call = turn(&stopped[0]).parts[1].as_tool().unwrap();
    assert_eq!(
        (call.verb.as_str(), call.state),
        ("Read", ToolState::Cancelled)
    );
}

#[test]
fn a_thread_as_blocks_says_one_of_althars_own_tools_in_plain_words_never_by_its_raw_name() {
    let part = |status: &str, running: bool, title: &str| {
        let thread = [tool(
            json!({ "title": title, "toolKind": "other", "status": status }),
        )];
        let shown = blocks(&source(&thread, running));
        let call = turn(&shown[0]).parts[0].as_tool().unwrap().clone();
        (call.verb, call.target)
    };
    let said = |verb: &str| (verb.to_owned(), "the task".to_owned());
    // OpenCode names them althar_<tool>.
    assert_eq!(
        part("completed", false, "althar_propose_plan"),
        said("Planned")
    );
    assert_eq!(
        part("in_progress", true, "mcp__althar__propose_plan"),
        said("Planning")
    );
    assert_eq!(
        part("completed", false, "mcp__althar__propose_plan"),
        said("Planned")
    );
    assert_eq!(
        part("failed", false, "mcp__althar__propose_plan"),
        said("Plan")
    );
}

#[test]
fn a_thread_as_blocks_takes_no_turn_before_althar_carried_the_step_on_after_a_restart_or_what_the_agent_read_since_for_the_one_running()
 {
    let earlier = vec![says("Reading."), tool(json!({ "status": "completed" }))];
    let live = |thread: &[ThreadItem]| -> usize {
        blocks(&source(thread, true))
            .iter()
            .filter(|block| matches!(block, Block::Turn(turn) if turn.live))
            .count()
    };
    let with_more = |more: ThreadItem| {
        let mut thread = earlier.clone();
        thread.push(more);
        thread
    };
    assert_eq!(live(&earlier), 1);
    // Started again after a restart, the turn running has said nothing yet.
    assert_eq!(
        live(&with_more(notice(
            json!({ "source": "runtime", "title": "Althar restarted; the step carried on from here." }),
            None
        ))),
        0
    );
    assert_eq!(live(&with_more(you("And the docs."))), 0);
    // What waits to interrupt it leaves it running.
    assert_eq!(live(&with_more(you_with("Stop.", queued(true)))), 1);
}

fn waiting_of(block: &Block) -> &althar_window::shared::thread::blocks::WaitingBlock {
    match block {
        Block::Waiting(waiting) => waiting,
        other => panic!("waiting, not {}", other.kind()),
    }
}

fn you_of(block: &Block) -> &althar_window::shared::thread::blocks::YouBlock {
    match block {
        Block::You(you) => you,
        other => panic!("you, not {}", other.kind()),
    }
}

#[test]
fn the_wait_for_a_reply_holds_where_the_reply_starts_while_the_agent_has_said_nothing_since_it_was_asked_and_leaves_the_reply_before_it_over()
 {
    let thread = [
        you("Why is it slow?"),
        says("The index is missing."),
        you("Add it, then."),
    ];
    let started = ThreadSource {
        turn_started: Some(NOW),
        ..source(&thread, true)
    };
    let waited = |seconds: f64| blocks_at(&started, &after(seconds));
    assert_eq!(kinds(&waited(1.0)), ["you", "turn", "you", "waiting"]);
    // Its time and what it said are the reply's own still, with nothing of it at work.
    let reply = waited(1.0);
    let held = turn(&reply[1]);
    assert!(!held.live);
    assert_eq!(held.took, "0s");
    assert!(held.doing.is_none());
    assert_eq!(held.said.len(), 1);
    assert_eq!(
        held.said[0].as_message().unwrap().text,
        "The index is missing."
    );
    // Seconds once they are worth saying, then that it's longer than usual.
    let last = |seconds: f64| {
        waited(seconds)
            .last()
            .map(|block| waiting_of(block).clone())
    };
    let one = last(1.0).unwrap();
    assert_eq!(
        (one.id.as_str(), one.took, one.slow),
        ("waiting", None, false)
    );
    let twelve = last(12.0).unwrap();
    assert_eq!((twelve.took.as_deref(), twelve.slow), (Some("12s"), false));
    let late = last(34.0).unwrap();
    assert_eq!((late.took.as_deref(), late.slow), (Some("34s"), true));
    // Between turns, nothing is waited for.
    assert_eq!(
        kinds(&blocks(&source(&thread, false))),
        ["you", "turn", "you"]
    );
}

#[test]
fn the_wait_for_a_reply_gives_its_place_to_the_first_words_a_thought_or_a_call_whichever_comes_first()
 {
    let thread = [you("Add it.")];
    let first = |streamed: Streamed| {
        let heard = IndexMap::from([("unread".to_owned(), streamed)]);
        kinds(&blocks_of(&source(&thread, true), &heard, &at, NOW))
    };
    assert_eq!(
        first(streamed(
            StreamedKind::AgentMessage,
            "claude-code",
            "On it",
            NOW
        )),
        ["you", "turn, live"]
    );
    assert_eq!(
        first(streamed(
            StreamedKind::AgentThought,
            "claude-code",
            "Hm",
            NOW
        )),
        ["you", "turn, live"]
    );
    let called = [you("Add it."), tool(json!({ "status": "in_progress" }))];
    assert_eq!(
        kinds(&blocks(&source(&called, true))),
        ["you", "turn, live"]
    );
}

#[test]
fn the_wait_for_a_reply_counts_from_when_it_was_sent_through_the_agents_start_and_from_when_its_turn_started_where_it_waited_behind_one()
 {
    let waiting =
        |thread: &[ThreadItem], turn_running: bool, reading: bool, started: Option<&str>| {
            let source = ThreadSource {
                reading,
                turn_started: started,
                ..source(thread, turn_running)
            };
            blocks_at(&source, &after(65.0))
                .last()
                .map(|block| waiting_of(block).clone())
                .unwrap()
        };
    // Sent with nothing to wait behind, it counts from then: while the agent starts, and once its turn has.
    let next = you("Next");
    let sent = [next.clone()];
    let one = waiting(&sent, false, true, None);
    assert_eq!((one.took.as_deref(), one.slow), (Some("1m 5s"), true));
    let started = after(60.0);
    let two = waiting(&sent, true, false, Some(&started));
    assert_eq!(two.took.as_deref(), Some("1m 5s"));
    // Sent while a turn was at work, and read after it, it counts from when the turn on it started.
    let behind = [
        you("First"),
        with(
            &says("Still on the first"),
            json!({ "createdAt": after(30.0) }),
        ),
        next,
    ];
    let three = waiting(&behind, true, false, Some(&started));
    assert_eq!((three.took.as_deref(), three.slow), (Some("5s"), false));
    // Where the turn heard of is the one before, from the message; where none is heard of yet, uncounted.
    let before = after(-600.0);
    let four = waiting(&behind, true, false, Some(&before));
    assert_eq!((four.took.as_deref(), four.slow), (Some("1m 5s"), true));
    let five = waiting(&behind, true, false, None);
    assert_eq!((five.took, five.slow), (None, false));
}

#[test]
fn the_wait_for_a_reply_lets_go_of_the_wait_once_a_turn_ended_on_what_was_asked_with_nothing_said_but_not_of_what_is_still_on_its_way()
 {
    let thread = [you("Go"), says("Done."), you("And the docs?")];
    let between = |ended: Option<&str>| {
        let source = ThreadSource {
            reading: true,
            turn_ended: ended,
            ..source(&thread, false)
        };
        kinds(&blocks(&source))
    };
    // A turn ended on it since it was sent, interrupted before its first word or done without one: nothing is waited for.
    assert_eq!(between(Some(&after(5.0))), ["you", "turn", "you"]);
    // The last turn ended before it, or none is heard of yet: it is still to be read.
    assert_eq!(
        between(Some(&after(-5.0))),
        ["you", "turn", "you", "waiting"]
    );
    assert_eq!(between(None), ["you", "turn", "you", "waiting"]);
    // While a turn runs on it, it is waited on whatever ended before.
    let ended = after(5.0);
    let running = ThreadSource {
        turn_ended: Some(&ended),
        ..source(&thread, true)
    };
    assert_eq!(kinds(&blocks(&running)), ["you", "turn", "you", "waiting"]);
    // Still on its way, queued in the store or the window's copy as it is sent, it is waited on however long ago it was sent.
    let waiting = [
        you("Go"),
        says("Done."),
        with(
            &you_with("And the docs?", queued(false)),
            json!({ "createdAt": after(-60.0) }),
        ),
    ];
    let on_its_way = ThreadSource {
        reading: true,
        turn_ended: Some(&ended),
        ..source(&waiting, false)
    };
    assert_eq!(
        kinds(&blocks(&on_its_way)),
        ["you", "turn", "you", "waiting"]
    );
    let mut sendings = Sendings::default();
    let (_, sent) = sendings.sending(
        &[you("Go"), says("Done.")],
        &Message {
            text: "And the docs?".to_owned(),
            ..Message::default()
        },
        NOW,
    );
    let much_later = after(60.0 * 60.0 * 24.0);
    let sent_now = ThreadSource {
        reading: true,
        turn_ended: Some(&much_later),
        sendings: Some(&sendings),
        ..source(&sent, false)
    };
    assert_eq!(kinds(&blocks(&sent_now)), ["you", "turn", "you", "waiting"]);
}

#[test]
fn the_wait_for_a_reply_lets_go_of_the_wait_once_the_person_stopped_the_turn_on_what_was_asked_whatever_session_starts_next()
 {
    let stop = notice(
        json!({ "source": "runtime", "role": "interrupted", "title": "Interrupted by you." }),
        None,
    );
    let thread = vec![you("Go"), says("Done."), you("."), stop];
    // A new session starting, which knows of no turn ended: what was stopped isn't waited on, however long ago.
    let stopped = ThreadSource {
        reading: true,
        turn_ended: None,
        ..source(&thread, false)
    };
    assert_eq!(
        kinds(&blocks_at(&stopped, &after(62_000.0))),
        ["you", "turn", "you", "interrupted"]
    );
    // Asked again since, the new ask is waited on.
    let mut again = thread.clone();
    again.push(you("Again"));
    let asked = ThreadSource {
        reading: true,
        ..source(&again, false)
    };
    assert_eq!(
        kinds(&blocks(&asked)),
        ["you", "turn", "you", "interrupted", "you", "waiting"]
    );
}

#[test]
fn the_wait_for_a_reply_has_what_waits_after_the_last_reply_asked_as_the_agent_starts_to_read_it_and_queued_where_nothing_will()
 {
    let thread = [
        you("Go"),
        says("Done."),
        you_with("And the docs?", queued(false)),
    ];
    let shown = |reading: bool| {
        blocks(&ThreadSource {
            reading,
            ..source(&thread, false)
        })
    };
    assert_eq!(kinds(&shown(true)), ["you", "turn", "you", "waiting"]);
    assert_eq!(you_of(&shown(true)[2]).delivery, Delivery::Delivered);
    assert_eq!(kinds(&shown(false)), ["you", "turn", "you"]);
    assert_eq!(you_of(&shown(false)[2]).delivery, Delivery::Queued);
    // Interrupting, it says so, read or not.
    let now = [you("Go"), says("Done."), you_with("Stop", queued(true))];
    let source = ThreadSource {
        reading: true,
        ..source(&now, false)
    };
    assert_eq!(you_of(&blocks(&source)[2]).delivery, Delivery::Interrupting);
}

#[test]
fn the_wait_for_a_reply_says_not_sent_of_what_no_agent_is_on_its_way_to_read_in_the_thread_never_waited_on_until_it_is_sent_again()
 {
    // Its lead couldn't start: an interrupting message as a queued one shown in the thread, neither with a wait after it.
    for interrupting in [false, true] {
        let thread = [
            you("Go"),
            says("Done."),
            you_with(
                "my message not sending",
                json!({ "state": "queued", "interrupting": interrupting, "unsent": true }),
            ),
        ];
        let shown = blocks(&ThreadSource {
            reading: false,
            queue: Some(false),
            ..source(&thread, false)
        });
        assert_eq!(kinds(&shown), ["you", "turn", "you"]);
        assert_eq!(you_of(&shown[2]).delivery, Delivery::NotSent);
        // Sent again, it is on its way at once.
        let again = blocks(&ThreadSource {
            reading: true,
            resending: true,
            ..source(&thread, false)
        });
        assert_eq!(
            you_of(&again[2]).delivery,
            if interrupting {
                Delivery::Interrupting
            } else {
                Delivery::Delivered
            }
        );
    }
    // One the composer's queue shows stays there, where it can be edited, as before.
    let waiting = [
        you("Go"),
        says("Done."),
        you_with(
            "Edit me",
            json!({ "state": "queued", "interrupting": false, "unsent": true }),
        ),
    ];
    let in_queue = ThreadSource {
        reading: false,
        queue: Some(true),
        ..source(&waiting, false)
    };
    assert_eq!(kinds(&blocks(&in_queue)), ["you", "turn"]);
    // An interrupting one is in the thread even then, not sent, never with a spinner.
    let now = [
        you("Go"),
        says("Done."),
        you_with(
            "Sent now",
            json!({ "state": "queued", "interrupting": true, "unsent": true }),
        ),
    ];
    let interrupting = ThreadSource {
        reading: false,
        queue: Some(true),
        ..source(&now, false)
    };
    assert_eq!(
        you_of(&blocks(&interrupting)[2]).delivery,
        Delivery::NotSent
    );
}

#[test]
fn the_wait_for_a_reply_says_what_its_failed_turn_held_for_the_person_waits_for_them_where_it_sits_never_in_the_queue_nor_waited_on()
 {
    let thread = [
        you("Go"),
        says("Done."),
        you_with(
            "Push the fix to main.",
            json!({ "state": "queued", "interrupting": false, "held": true }),
        ),
        says("Fine, from a socket."),
    ];
    // Behind a turn running, or with the agent reading, it stays where it is, saying so: nothing but the person's word sends it.
    for reading in [false, true] {
        let shown = blocks(&ThreadSource {
            reading,
            queue: Some(true),
            ..source(&thread, false)
        });
        assert_eq!(kinds(&shown), ["you", "turn", "you", "turn"]);
        let held = you_of(&shown[2]);
        assert_eq!(
            (held.delivery, held.text.as_str()),
            (Delivery::Held, "Push the fix to main.")
        );
    }
    assert!(
        Sendings::default()
            .queued_of(&thread, true, false)
            .is_empty()
    );
}

#[test]
fn the_wait_for_a_reply_waits_on_what_the_coordinator_passed_on_and_on_what_opens_the_thread_from_outside_it_but_not_on_what_waits_behind_a_turn()
 {
    let passed = notice(
        json!({ "source": "runtime", "title": "From the coordinator:", "description": "Ship it.", "role": "relayed" }),
        None,
    );
    let thread = [says("Done."), passed];
    assert_eq!(
        kinds(&blocks(&source(&thread, true))),
        ["turn", "divider", "waiting"]
    );
    // Any other line of Althar's is no ask: the turn before it runs on.
    let news = notice(
        json!({ "source": "runtime", "title": "Codex takes over." }),
        None,
    );
    let thread = [you("Go"), says("On it."), news];
    assert_eq!(
        kinds(&blocks(&source(&thread, true))),
        ["you", "turn, live", "divider"]
    );
    // A task's request opens its thread above its items: the lead's first turn answers it.
    let opened = ThreadSource {
        opened_at: Some(NOW),
        ..source(&[], true)
    };
    assert_eq!(kinds(&blocks(&opened)), ["waiting"]);
    let said = [says("On it.")];
    let opened = ThreadSource {
        opened_at: Some(NOW),
        ..source(&said, true)
    };
    assert_eq!(kinds(&blocks(&opened)), ["turn, live"]);
    // What waits behind the turn, or interrupts it, isn't read yet: the turn runs on.
    let running = vec![you("Go"), tool(json!({ "status": "in_progress" }))];
    let with_more = |more: ThreadItem| {
        let mut thread = running.clone();
        thread.push(more);
        thread
    };
    let behind = with_more(you_with("Then this", queued(false)));
    assert_eq!(
        kinds(&blocks(&source(&behind, true))),
        ["you", "turn, live"]
    );
    let stop = with_more(you_with("Stop", queued(true)));
    assert_eq!(
        kinds(&blocks(&source(&stop, true))),
        ["you", "turn, live", "you"]
    );
}

/// What a block folds and what it leaves open, by the kinds of their parts.
fn counts(block: &Block) -> (Vec<&'static str>, Vec<&'static str>) {
    let turn = turn(block);
    (part_kinds(&turn.work), part_kinds(&turn.said))
}

fn is(counted: (Vec<&'static str>, Vec<&'static str>), work: &[&str], said: &[&str]) -> bool {
    counted.0 == work && counted.1 == said
}

#[test]
fn work_folded_folds_a_turn_under_how_long_it_worked_all_but_its_last_message() {
    let thread = [
        you("Why is it slow?"),
        says("Looking."),
        tool(json!({})),
        later(
            &tool(json!({ "title": "Run tests", "toolKind": "execute", "command": "npm test" })),
            30.0,
        ),
        later(&says("The index is missing."), 125.0),
        later(
            &notice(
                json!({ "severity": "warning", "title": "Context is filling up" }),
                Some("claude-code"),
            ),
            125.0,
        ),
    ];
    let shown = blocks(&source(&thread, false));
    let folded = turn(&shown[1]);
    assert!(!folded.live);
    assert_eq!(folded.took, "2m 5s");
    assert!(folded.doing.is_none());
    assert!(is(
        counts(&shown[1]),
        &["message", "tool", "tool", "notice"],
        &["message"]
    ));
    // A turn that only spoke has nothing to fold; one that said nothing folds whole.
    let spoke = [says("Hi.")];
    assert!(is(
        counts(&blocks(&source(&spoke, false))[0]),
        &[],
        &["message"]
    ));
    let silent = [tool(json!({})), thinks("Hm")];
    assert!(is(
        counts(&blocks(&source(&silent, false))[0]),
        &["tool", "thought"],
        &[]
    ));
}

#[test]
fn work_folded_leaves_out_of_the_fold_an_error_that_ended_a_turn_and_only_one_that_ended_it() {
    let failed = || {
        notice(
            json!({ "severity": "error", "title": "OpenCode couldn't answer.", "description": "Endpoint is unavailable." }),
            Some("claude-code"),
        )
    };
    let counted = |thread: &[ThreadItem]| counts(&blocks(&source(thread, false))[0]);
    assert!(is(counted(&[failed()]), &[], &["notice"]));
    assert!(is(
        counted(&[says("Looking."), tool(json!({})), failed()]),
        &["tool"],
        &["message", "notice"]
    ));
    // Said after the error, the agent carried on: the error folds with the work.
    assert!(is(
        counted(&[tool(json!({})), failed(), says("Done after all.")]),
        &["tool", "notice"],
        &["message"]
    ));
    // A warning that ends a turn folds as before.
    let warned = notice(
        json!({ "severity": "warning", "title": "Context is filling up" }),
        Some("claude-code"),
    );
    assert!(is(
        counted(&[says("Hi."), warned]),
        &["notice"],
        &["message"]
    ));
}

#[test]
fn work_folded_folds_a_running_turn_too_saying_how_long_it_has_worked_so_far_and_what_it_is_doing_now()
 {
    let thread = [
        you("Go"),
        says("I’ll look at the call."),
        tool(json!({ "status": "in_progress", "locations": [{ "path": "/w/kestrel/src/a.ts" }] })),
    ];
    let shown = blocks_at(&source(&thread, true), &after(72.0));
    let running = turn(&shown[1]);
    // What it said on the way is its work, with its steps; what it does now is its latest step, as it runs.
    assert!(running.live);
    assert_eq!(running.took, "1m 12s");
    let doing = running.doing.as_ref().unwrap();
    assert_eq!(
        (doing.tool, doing.text.as_str()),
        (Some(ToolKind::Read), "Reading src/a.ts")
    );
    assert!(is(counts(&shown[1]), &["message", "tool"], &[]));
    // Writing, what it writes stands apart, where its answer will, and no step is said.
    let mut writing_thread = thread.to_vec();
    writing_thread.push(says("Found it."));
    let writing = blocks(&source(&writing_thread, true));
    assert!(turn(&writing[1]).doing.is_none());
    assert!(is(counts(&writing[1]), &["message", "tool"], &["message"]));
    // Thinking, the line says so, by the thought's latest heading where it has one; the thought itself stays in the work.
    let doing_of = |thread: &[ThreadItem]| {
        let shown = blocks(&source(thread, true));
        let doing = turn(&shown[0]).doing.clone().unwrap();
        (doing.tool, doing.text)
    };
    let thinking = [thinks("Hm")];
    let shown = blocks(&source(&thinking, true));
    assert_eq!(doing_of(&thinking), (None, "Thinking".to_owned()));
    let Part::Thought(thought) = &turn(&shown[0]).work[0] else {
        panic!("a thought")
    };
    assert!(thought.live);
    assert_eq!(
        doing_of(&[thinks("**Reading the call**\n\nIt retries.")]),
        (None, "Reading the call".to_owned())
    );
    // A plan, or Althar's note, isn't a step: before any, it is thinking.
    assert_eq!(
        doing_of(&[plan(&[("Test", "pending")])]),
        (None, "Thinking".to_owned())
    );
    assert_eq!(
        doing_of(&[notice(json!({ "title": "Hm" }), Some("claude-code"))]),
        (None, "Thinking".to_owned())
    );
}

#[test]
fn work_folded_has_a_running_turns_work_over_once_what_it_writes_after_it_is_its_answer_as_codex_says_else_once_it_is_more_than_a_note()
 {
    let work = vec![
        you("What runs?"),
        says("I’ll check the board."),
        tool(json!({ "status": "completed" })),
    ];
    let marked =
        |text: &str, answer: bool| with(&says(text), json!({ "content": { "answer": answer } }));
    let writing = |message: &ThreadItem| {
        let mut thread = work.clone();
        thread.push(later(message, 20.0));
        let shown = blocks_at(&source(&thread, true), &after(60.0));
        turn(&shown[1]).clone()
    };
    // Codex says so: its answer from its first word, its work as long as it took until then.
    let answered = writing(&marked("Two", true));
    assert!(answered.live && answered.answering && answered.doing.is_none());
    assert_eq!(answered.took, "20s");
    // A word on the way, however long, is not: its work goes on.
    let long = writing(&marked(&"Now the tasks. ".repeat(30), false));
    assert!(!long.answering);
    assert_eq!(long.took, "1m 0s");
    // Where the agent doesn't say: a sentence or two is a word on the way; more, or a list, a table or code, is its answer.
    assert!(!writing(&says("Now the second task.")).answering);
    assert!(writing(&says("Two tasks run:\n\n- Checkout\n- Search")).answering);
    assert!(writing(&says("| Task | State |")).answering);
    assert!(writing(&says(&"word ".repeat(70))).answering);
    // Before any work, nor over, there is no work to fold.
    let before = [you("Hi"), marked("Hello.", true)];
    assert!(!turn(&blocks(&source(&before, true))[1]).answering);
    let mut over = work.clone();
    over.push(marked("Two", true));
    let over = blocks(&source(&over, false));
    assert!(!turn(&over[1]).live && !turn(&over[1]).answering);
}

#[test]
fn work_folded_folds_all_of_a_turn_a_steps_result_ends_and_stands_the_result_under_it_a_tasks_card_is_a_block_of_its_own()
 {
    let result = later(
        &step(json!({ "step": "implement", "summary": "Added the retry." })),
        90.0,
    );
    let thread = [tool(json!({})), says("Done."), result, card(task_card())];
    let shown = blocks(&source(&thread, false));
    assert_eq!(kinds(&shown), ["turn", "step", "card"]);
    assert_eq!(turn(&shown[0]).took, "1m 30s");
    assert!(is(counts(&shown[0]), &["tool", "message"], &[]));
    let Block::Step(reported) = &shown[1] else {
        panic!("a step")
    };
    assert_eq!(
        (
            reported.result.step.as_str(),
            reported.result.summary.as_str()
        ),
        ("implement", "Added the retry.")
    );
    let Block::Card { card, .. } = &shown[2] else {
        panic!("a card")
    };
    assert_eq!(card.slug, "add-a-retry");
}

#[test]
fn work_folded_folds_what_the_agent_says_after_its_step_reported_with_the_work_that_led_to_it_once_it_has_said_it()
 {
    let thread = [
        tool(json!({})),
        step(json!({ "summary": "Added the retry." })),
        later(&says("A review starts now."), 12.0),
    ];
    let shown = blocks(&source(&thread, false));
    assert_eq!(kinds(&shown), ["turn", "step"]);
    assert!(is(counts(&shown[0]), &["tool", "message"], &[]));
    assert_eq!(turn(&shown[0]).took, "12s");
    // While it is still saying it, it stays where it is.
    assert_eq!(
        kinds(&blocks(&source(&thread, true))),
        ["turn", "step", "turn, live"]
    );
}

#[test]
fn work_folded_keeps_a_run_the_lead_starts_on_its_own_after_its_steps_result_as_a_turn_of_its_own_with_its_last_message_in_the_open()
 {
    let thread = [
        tool(json!({})),
        step(json!({ "summary": "Published." })),
        later(&tool(json!({})), 60.0),
        later(&says("The log was under the build output."), 70.0),
        later(&says("Branch coverage clears 90%."), 80.0),
    ];
    let shown = blocks(&source(&thread, false));
    assert_eq!(kinds(&shown), ["turn", "step", "turn"]);
    assert!(is(counts(&shown[2]), &["tool", "message"], &["message"]));
    assert_eq!(
        turn(&shown[2]).said[0].as_message().unwrap().text,
        "Branch coverage clears 90%."
    );
}

fn thought_took(part: &Part) -> Option<Option<String>> {
    match part {
        Part::Thought(thought) => Some(thought.took.clone()),
        _ => None,
    }
}

fn is_live(part: &Part) -> Option<bool> {
    match part {
        Part::Message(message) => Some(message.live),
        Part::Thought(thought) => Some(thought.live),
        _ => None,
    }
}

#[test]
fn thinking_as_it_goes_and_once_it_is_done_says_how_long_each_thought_took_until_what_came_next_and_nothing_for_one_under_a_second_or_the_last_of_a_turn()
 {
    let thread = [
        written(&thinks("Where is the call?"), &after(0.0)),
        written(&tool(json!({})), &after(14.0)),
        written(&thinks("Quick."), &after(15.0)),
        written(&says("Found it."), &after(15.5)),
        written(&thinks("Trailing."), &after(20.0)),
    ];
    let shown = blocks(&source(&thread, false));
    let took: Vec<Option<String>> = turn(&shown[0])
        .parts
        .iter()
        .filter_map(thought_took)
        .collect();
    assert_eq!(took, [Some("14s".to_owned()), None, None]);
    assert!(
        !turn(&shown[0])
            .parts
            .iter()
            .any(|part| is_live(part) == Some(true))
    );
}

#[test]
fn thinking_as_it_goes_and_once_it_is_done_times_a_turns_last_thought_until_the_turn_ended_where_it_ended_thinking_as_one_stopped()
 {
    let thread = vec![
        written(&you("Go"), &after(0.0)),
        written(&says("On it."), &after(1.0)),
        written(&thinks("Where is the call?"), &after(2.0)),
    ];
    let ended = after(14.0);
    let first_turn = |thread: &[ThreadItem], ended: Option<&str>| {
        let source = ThreadSource {
            turn_ended: ended,
            ..source(thread, false)
        };
        blocks(&source)
            .into_iter()
            .find(|block| block.kind() == "turn")
            .unwrap()
    };
    let last_took = |block: &Block| thought_took(turn(block).parts.last().unwrap()).unwrap();
    let ended_turn = first_turn(&thread, Some(&ended));
    assert_eq!(last_took(&ended_turn), Some("12s".to_owned()));
    assert_eq!(turn(&ended_turn).took, "13s");
    // The person stopped it: the line that says so comes after it, and its thought still ran until then.
    let mut stopped = thread.clone();
    stopped.push(written(
        &notice(
            json!({ "source": "runtime", "role": "interrupted", "title": "Interrupted by you." }),
            None,
        ),
        &after(14.0),
    ));
    let source_stopped = ThreadSource {
        turn_ended: Some(&ended),
        ..source(&stopped, false)
    };
    let interrupted = blocks(&source_stopped);
    assert!(kinds(&interrupted).contains(&"interrupted".to_owned()));
    let the_turn = interrupted
        .iter()
        .find(|block| block.kind() == "turn")
        .unwrap();
    assert_eq!(last_took(the_turn), Some("12s".to_owned()));
    // Not known, it says only that it thought.
    assert_eq!(last_took(&first_turn(&thread, None)), None);
    // Asked again since, the end said is a later turn's.
    let mut again = thread.clone();
    again.push(written(&you("And?"), &after(5.0)));
    let source_again = ThreadSource {
        turn_ended: Some(&ended),
        ..source(&again, false)
    };
    let shown = blocks(&source_again);
    let first = shown.iter().find(|block| block.kind() == "turn").unwrap();
    assert_eq!(last_took(first), None);
}

#[test]
fn thinking_as_it_goes_and_once_it_is_done_marks_what_a_running_turn_is_writing_now_live_thought_or_message_and_nothing_before_it()
 {
    let thinking = [
        written(&says("On it."), &after(0.0)),
        written(&thinks("Where is"), &after(3.0)),
    ];
    let shown = blocks_at(&source(&thinking, true), &after(9.0));
    let parts = &turn(&shown[0]).parts;
    assert_eq!(
        parts.iter().map(is_live).collect::<Vec<_>>(),
        [Some(false), Some(true)]
    );
    // Still thinking, how long isn't said yet.
    assert_eq!(thought_took(parts.last().unwrap()), Some(None));
    let writing = [
        written(&thinks("Where is the call?"), &after(0.0)),
        written(&says("Found"), &after(6.0)),
    ];
    let shown = blocks(&source(&writing, true));
    let parts = &turn(&shown[0]).parts;
    assert_eq!(
        parts.iter().map(is_live).collect::<Vec<_>>(),
        [Some(false), Some(true)]
    );
    assert_eq!(thought_took(&parts[0]), Some(Some("6s".to_owned())));
}

#[test]
fn thinking_as_it_goes_and_once_it_is_done_shows_a_message_the_store_hasnt_placed_yet_live_from_its_first_words()
 {
    let streaming = IndexMap::from([(
        "m9".to_owned(),
        streamed(StreamedKind::AgentThought, "claude-code", "Hm", NOW),
    )]);
    let thread = [you("Go")];
    let shown = blocks_of(&source(&thread, true), &streaming, &at, NOW);
    let first = shown.iter().find(|block| block.kind() == "turn").unwrap();
    let [Part::Thought(thought)] = turn(first).parts.as_slice() else {
        panic!("a thought")
    };
    assert_eq!(
        (thought.id.as_str(), thought.text.as_str(), thought.live),
        ("m9", "Hm", true)
    );
}

fn call_of(item: &ThreadItem) -> althar_contract::ToolCallItemContent {
    match item {
        ThreadItem::ToolCallItem(call) => call.content.clone(),
        _ => panic!("a tool call"),
    }
}

fn first_tool(thread: &[ThreadItem], running: bool) -> ToolPart {
    let shown = blocks(&source(thread, running));
    turn(&shown[0])
        .parts
        .iter()
        .find_map(|part| part.as_tool().cloned())
        .expect("a tool call")
}

const ALL_KINDS: [ToolKind; 17] = [
    ToolKind::Read,
    ToolKind::List,
    ToolKind::Search,
    ToolKind::Edit,
    ToolKind::Create,
    ToolKind::Delete,
    ToolKind::Move,
    ToolKind::Run,
    ToolKind::Think,
    ToolKind::Fetch,
    ToolKind::Mcp,
    ToolKind::Agent,
    ToolKind::PullRequest,
    ToolKind::Comment,
    ToolKind::Push,
    ToolKind::Skill,
    ToolKind::Other,
];

#[test]
fn tool_calls_maps_acps_kinds_to_the_kits_and_anything_else_to_other() {
    let mapped: Vec<ToolKind> = [
        "read",
        "edit",
        "delete",
        "move",
        "search",
        "execute",
        "think",
        "fetch",
        "switch_mode",
    ]
    .into_iter()
    .map(tool_kind_of)
    .collect();
    assert_eq!(
        mapped,
        [
            ToolKind::Read,
            ToolKind::Edit,
            ToolKind::Delete,
            ToolKind::Move,
            ToolKind::Search,
            ToolKind::Run,
            ToolKind::Think,
            ToolKind::Fetch,
            ToolKind::Other
        ]
    );
    assert!(ALL_KINDS.iter().all(|kind| {
        let verb = verbs(*kind);
        !verb.plain.is_empty() && !verb.running.is_empty() && !verb.done.is_empty()
    }));
}

#[test]
fn tool_calls_says_what_it_does_as_it_stands_running_done_or_the_plain_verb_when_declined_failed_or_stopped_but_a_failed_command_ran()
 {
    assert_eq!(tool_state_of("completed", false, false), ToolState::Done);
    assert_eq!(tool_state_of("failed", true, false), ToolState::Failed);
    assert_eq!(
        tool_state_of("in_progress", true, false),
        ToolState::Running
    );
    assert_eq!(tool_state_of("pending", false, false), ToolState::Cancelled);
    assert_eq!(tool_state_of("failed", false, true), ToolState::Declined);
    assert_eq!(plan_state_of("pending", true), PlanState::Queued);
    let said: Vec<&str> = [
        ToolState::Running,
        ToolState::Done,
        ToolState::Declined,
        ToolState::Failed,
        ToolState::Cancelled,
    ]
    .into_iter()
    .map(|state| verb_for(ToolKind::Run, state))
    .collect();
    assert_eq!(said, ["Running", "Ran", "Run", "Ran", "Run"]);
    assert_eq!(verb_for(ToolKind::Edit, ToolState::Failed), "Edit");
}

#[test]
fn tool_calls_says_on_a_refused_call_who_refused_it_and_why_and_nothing_where_the_person_did() {
    use althar_contract::ToolCallItemContentDeclinedBy::{Coordinator, Person, Rules};
    assert_eq!(
        declined_words(
            Some(Rules),
            Some("`git pull` changes the repository; this role only reads.")
        )
        .as_deref(),
        Some("Althar’s rules: git pull changes the repository; this role only reads")
    );
    assert_eq!(
        declined_words(Some(Coordinator), Some("Outside the task.")).as_deref(),
        Some("The coordinator: Outside the task")
    );
    assert_eq!(
        declined_words(Some(Rules), None).as_deref(),
        Some("Althar’s rules")
    );
    assert_eq!(declined_words(Some(Person), Some("Not today")), None);
    let refused = [tool(
        json!({ "toolKind": "execute", "declined": true, "command": "git pull", "declinedBy": "rules", "declinedWhy": "No writes." }),
    )];
    let call = first_tool(&refused, false);
    assert_eq!(call.state, ToolState::Declined);
    assert_eq!(call.why.as_deref(), Some("Althar’s rules: No writes"));
}

#[test]
fn tool_calls_keeps_a_call_the_persons_own_rule_refused_as_the_rules_words_for_althars_line_under_it()
 {
    let refused = [tool(json!({
        "toolKind": "execute", "declined": true, "command": "rm -rf ~/Library", "declinedBy": "rules",
        "declinedWhy": "Refused by your rule `rm -rf ~/Library`.",
    }))];
    let call = first_tool(&refused, false);
    assert_eq!(call.state, ToolState::Declined);
    assert_eq!(
        call.refused.as_deref(),
        Some("Refused by your rule `rm -rf ~/Library`.")
    );
    assert_eq!(call.why, None);
}

#[test]
fn tool_calls_keeps_which_server_was_down_under_a_call_to_it_that_failed_and_nothing_under_one_that_went_through()
 {
    let part_of = |status: &str| {
        let call = [tool(json!({
            "title": "mcp__linear__save_issue", "toolKind": "other", "status": status,
            "server": { "name": "linear", "down": "needs-auth", "agentId": "claude-code" },
        }))];
        first_tool(&call, false)
    };
    let failed = part_of("failed").server.expect("a server");
    assert_eq!(
        (
            failed.name.as_str(),
            failed.down.as_str(),
            failed.agent_id.as_deref()
        ),
        ("linear", "needs-auth", Some("claude-code"))
    );
    assert!(part_of("completed").server.is_none());
}

#[test]
fn tool_calls_makes_a_skill_loaded_a_row_naming_it_and_a_read_of_its_file_a_row_saying_so() {
    let part_of = |content: Value| {
        let thread = [tool(content)];
        let source = ThreadSource {
            worktree: Some("/w"),
            ..source(&thread, false)
        };
        let shown = blocks(&source);
        turn(&shown[0]).parts[0].as_tool().cloned().unwrap()
    };
    let loaded = part_of(json!({
        "title": "Load skill: mine", "toolKind": "other", "skill": { "names": ["mine"], "reported": true },
    }));
    assert_eq!(
        (
            loaded.tool_kind,
            loaded.verb.as_str(),
            loaded.target.as_str()
        ),
        (ToolKind::Skill, "Loaded skill", "mine")
    );
    let read = part_of(json!({
        "title": "Read file '/h/mine/SKILL.md'", "toolKind": "read", "locations": [{ "path": "/h/mine/SKILL.md" }],
        "skill": { "names": ["mine"], "reported": false },
    }));
    assert_eq!(
        (read.tool_kind, read.verb.as_str(), read.target.as_str()),
        (ToolKind::Skill, "Read skill", "mine")
    );
    // A command that printed one is still what it ran.
    let ran = part_of(json!({
        "title": "cat", "toolKind": "execute", "command": "cat /h/mine/SKILL.md && git status",
        "skill": { "names": ["mine"], "reported": false },
    }));
    assert_eq!(
        (ran.tool_kind, ran.verb.as_str(), ran.target.as_str()),
        (ToolKind::Run, "Ran", "cat /h/mine/SKILL.md && git status")
    );
    assert_eq!(ran.skills.unwrap().names, ["mine"]);
}

#[test]
fn tool_calls_says_what_it_acted_on_the_file_the_command_or_its_title() {
    let target =
        |content: Value, worktree: Option<&str>| target_of(&call_of(&tool(content)), worktree);
    assert_eq!(
        target(json!({ "locations": [{ "path": "/w/a.ts" }] }), Some("/w")),
        "a.ts"
    );
    assert_eq!(
        target(
            json!({ "locations": [{ "path": "/elsewhere/a.ts" }] }),
            Some("/w")
        ),
        "/elsewhere/a.ts"
    );
    assert_eq!(
        target(json!({ "locations": [{ "path": "/w/a.ts" }] }), None),
        "/w/a.ts"
    );
    assert_eq!(
        target(json!({ "command": "bun test" }), Some("/w")),
        "bun test"
    );
    assert_eq!(
        target(
            json!({ "title": "Write hello.txt", "toolKind": "edit" }),
            Some("/w")
        ),
        "hello.txt"
    );
    assert_eq!(
        target(
            json!({ "title": "mcp__linear__search", "toolKind": "other" }),
            Some("/w")
        ),
        "Search"
    );
    assert_eq!(
        target(
            json!({ "title": "format sql", "toolKind": "other" }),
            Some("/w")
        ),
        "format sql"
    );
    assert_eq!(
        target(
            json!({ "title": "Use format_sql", "toolKind": "other" }),
            Some("/w")
        ),
        "format_sql"
    );
    // A command's title is the command: none of it is a verb to take off.
    assert_eq!(
        target(
            json!({ "title": "grep -n \"touch\" src/hall.css", "toolKind": "execute" }),
            Some("/w")
        ),
        "grep -n \"touch\" src/hall.css"
    );
    // Codex's titles start with a verb of their own, which the row's verb says already.
    assert_eq!(
        target(
            json!({ "title": "Run command", "toolKind": "execute" }),
            Some("/w")
        ),
        "command"
    );
    assert_eq!(
        target(
            json!({ "title": "Read file", "toolKind": "read" }),
            Some("/w")
        ),
        "file"
    );
    assert_eq!(
        target(
            json!({ "title": "List files", "toolKind": "search" }),
            Some("/w")
        ),
        "files"
    );
}

#[test]
fn tool_calls_carries_the_rule_that_let_a_call_through_without_asking_and_nothing_where_none_did() {
    let thread = [
        tool(json!({
            "command": "git status --short", "toolKind": "execute",
            "allowedBy": { "pattern": "git status", "match": "prefix" },
        })),
        tool(json!({ "command": "ls", "toolKind": "execute" })),
    ];
    let shown = blocks(&source(&thread, false));
    let allowed: Vec<Option<Value>> = turn(&shown[0])
        .parts
        .iter()
        .filter_map(|part| part.as_tool())
        .map(|call| {
            call.allowed_by
                .as_ref()
                .map(|allowed| serde_json::to_value(allowed).unwrap())
        })
        .collect();
    assert_eq!(
        allowed,
        [
            Some(json!({ "pattern": "git status", "match": "prefix" })),
            None
        ]
    );
}

fn arrival_kinds(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .map(|block| match block {
            Block::Arrival(arrival) => {
                format!("{}×{}", arrival.arrival.kind.as_str(), arrival.count)
            }
            other => other.kind().to_owned(),
        })
        .collect()
}

fn build(thread: &[ThreadItem]) -> Vec<Block> {
    blocks_of(
        &source(thread, false),
        &no_streaming(),
        &|iso| iso.to_owned(),
        NOW,
    )
}

fn passed(id: &str, place: &str) -> ThreadItem {
    with(
        &arrival(
            json!({ "kind": "checks", "from": null, "text": null, "passed": 3, "failed": 0, "where": place }),
        ),
        json!({ "id": id }),
    )
}

fn failed_checks(id: &str) -> ThreadItem {
    with(
        &arrival(
            json!({ "kind": "checks", "from": null, "text": null, "passed": 1, "failed": 2, "where": "PR #766" }),
        ),
        json!({ "id": id }),
    )
}

#[test]
fn repeated_host_news_in_a_thread_folds_back_to_back_lines_of_the_same_outcome_on_the_same_pr_into_the_latest_counted()
 {
    let shown = build(&[passed("a1", "PR #766"), passed("a2", "PR #766")]);
    assert_eq!(arrival_kinds(&shown), ["checks×2"]);
    assert_eq!(shown[0].id(), "a1");
}

#[test]
fn repeated_host_news_in_a_thread_keeps_a_lone_line_uncounted_and_other_prs_other_outcomes_and_lines_split_by_something_else_apart()
 {
    assert_eq!(
        arrival_kinds(&build(&[passed("a1", "PR #766")])),
        ["checks×1"]
    );
    assert_eq!(
        arrival_kinds(&build(&[passed("a1", "PR #766"), passed("a2", "PR #767")])),
        ["checks×1", "checks×1"]
    );
    assert_eq!(
        arrival_kinds(&build(&[
            passed("a1", "PR #766"),
            failed_checks("a2"),
            passed("a3", "PR #766")
        ])),
        ["checks×1", "checks×1", "checks×1"]
    );
    assert_eq!(
        arrival_kinds(&build(&[
            passed("a1", "PR #766"),
            you("Hi"),
            passed("a2", "PR #766")
        ])),
        ["checks×1", "you", "checks×1"]
    );
}

#[test]
fn repeated_host_news_in_a_thread_keeps_same_numbered_prs_in_different_repositories_apart() {
    let at = |id: &str, url: &str| {
        with(
            &arrival(
                json!({ "kind": "checks", "from": null, "text": null, "passed": 3, "failed": 0, "url": url }),
            ),
            json!({ "id": id }),
        )
    };
    assert_eq!(
        arrival_kinds(&build(&[
            at("a1", "https://github.com/o/x/pull/12"),
            at("a2", "https://github.com/o/y/pull/12")
        ])),
        ["checks×1", "checks×1"]
    );
}

#[test]
fn repeated_host_news_in_a_thread_folds_failures_only_when_they_show_the_same_details() {
    let bad = |id: &str, failing: &[&str]| {
        with(
            &arrival(
                json!({ "kind": "checks", "from": null, "text": null, "passed": 1, "failed": 1, "failing": failing }),
            ),
            json!({ "id": id }),
        )
    };
    assert_eq!(
        arrival_kinds(&build(&[bad("a1", &["lint"]), bad("a2", &["test"])])),
        ["checks×1", "checks×1"]
    );
    assert_eq!(
        arrival_kinds(&build(&[bad("a1", &["lint"]), bad("a2", &["lint"])])),
        ["checks×2"]
    );
}

#[test]
fn repeated_host_news_in_a_thread_never_folds_what_people_said() {
    assert_eq!(
        arrival_kinds(&build(&[
            arrival(json!({ "text": "a" })),
            arrival(json!({ "text": "a" }))
        ])),
        ["comment×1", "comment×1"]
    );
}

const PULL: &str = "https://github.com/kestrel/api/pull/";

fn moving(state: &str) -> ThreadItem {
    merge_line(json!({
        "rows": [{ "number": 1224, "title": "Plan card offers Runs on", "url": format!("{PULL}1224"), "state": state }],
    }))
}

fn kept(id: &str, label: &str, url: Option<&str>, quiet: bool) -> ThreadItem {
    notice(
        json!({
            "title": format!("Kept your errand: merge {label}"),
            "source": "runtime",
            "errand": {
                "id": id, "quiet": quiet,
                "merges": [{ "label": label, "url": url, "task": if url.is_none() { Some(format!("task_{id}")) } else { None }, "once": "once its checks pass" }],
            },
        }),
        None,
    )
}

fn other_tool(title: &str) -> ThreadItem {
    tool(json!({ "title": title, "toolKind": "other", "status": "completed" }))
}

#[test]
fn merges_on_their_way_pinned_on_the_composers_edge_folds_a_merge_errands_lines_so_the_turn_that_kept_them_reads_as_one_and_keeps_a_moving_card_out_of_the_thread_for_the_pill()
 {
    let thread = [
        you("see everything thru to main"),
        says("Queuing #1224."),
        kept("e1", "#1224", Some(&format!("{PULL}1224")), true),
        other_tool("keep_errand"),
        moving("checks"),
        kept("e2", "Keep for later", None, true),
    ];
    // No line across the thread, no second turn of the coordinator's with nothing but a call in it, and nothing at its foot.
    assert_eq!(kinds(&blocks(&source(&thread, false))), ["you", "turn"]);
}

#[test]
fn merges_on_their_way_pinned_on_the_composers_edge_leaves_the_threads_end_to_what_was_said_since_and_to_a_reply_on_its_way()
 {
    let thread = vec![
        says("Queuing #1224."),
        moving("checks"),
        you("anything else?"),
        says("Nothing else."),
    ];
    assert_eq!(
        kinds(&blocks(&source(&thread, false))),
        ["turn", "you", "turn"]
    );
    let mut asking = thread.clone();
    asking.push(you("and now?"));
    let shown = blocks(&source(&asking, true));
    assert_eq!(shown.last().map(Block::kind), Some("waiting"));
}

#[test]
fn merges_on_their_way_pinned_on_the_composers_edge_stands_folded_where_it_was_asked_once_all_are_in_its_pills_line_done()
 {
    let thread = [says("Queuing #1224."), moving("merged"), says("All in.")];
    assert_eq!(
        kinds(&blocks(&source(&thread, false))),
        ["turn", "merge_line", "turn"]
    );
}

#[test]
fn merges_on_their_way_pinned_on_the_composers_edge_goes_by_each_errands_newest_line_a_merge_with_nothing_left_is_off_the_pill_and_one_that_needs_the_person_stays_a_line()
 {
    let done = notice(
        json!({
            "title": "Merged #1300. Errand done", "source": "runtime",
            "errand": { "id": "e1", "quiet": true, "merges": [] },
        }),
        None,
    );
    let held = notice(
        json!({
            "title": "Errand on hold: merge #1301 — its checks failed. Say go ahead to continue.",
            "source": "runtime",
            "errand": { "id": "e2", "quiet": false, "merges": [{ "label": "#1301", "url": format!("{PULL}1301"), "task": null, "once": "" }] },
        }),
        None,
    );
    let thread = [
        kept("e1", "#1300", Some(&format!("{PULL}1300")), true),
        done,
        held,
    ];
    assert_eq!(kinds(&blocks(&source(&thread, false))), ["divider"]);
}

#[test]
fn merges_on_their_way_pinned_on_the_composers_edge_leaves_a_line_of_althars_own_that_isnt_a_merge_errands_as_it_was()
 {
    let thread = [notice(
        json!({ "title": "Switched to Codex", "source": "runtime" }),
        None,
    )];
    assert_eq!(kinds(&blocks(&source(&thread, false))), ["divider"]);
}

fn left_out(servers: Value) -> althar_contract::NoticeItemContent {
    serde_json::from_value(json!({
        "title": "stored title", "description": "stored description", "source": "agent", "severity": "info",
        "copy": { "key": "mcpLeftOut", "with": { "worker": "hermes-box", "servers": servers.to_string() } },
    }))
    .unwrap()
}

fn stored() -> (String, Option<String>) {
    (
        "stored title".to_owned(),
        Some("stored description".to_owned()),
    )
}

#[test]
fn the_mcp_servers_a_lead_started_without_on_its_worker_names_one_or_says_how_many_each_with_why_in_the_language_in_use()
 {
    assert_eq!(
        notice_words(&left_out(
            json!([{ "name": "playwright", "why": "update" }])
        )),
        (
            "playwright isn’t on hermes-box.".to_owned(),
            Some("Update hermes-box to give its leads playwright.".to_owned())
        )
    );
    assert_eq!(
        notice_words(&left_out(json!([
            { "name": "playwright", "why": "missing", "program": "docker" },
            { "name": "site-browser", "why": "checking", "program": "uvx" },
            { "name": "linear", "why": "unreachable" },
        ]))),
        (
            "3 of its MCP servers aren’t on hermes-box.".to_owned(),
            Some(
                "playwright starts docker, which isn’t installed on hermes-box. hermes-box is still getting uvx ready for site-browser. linear can’t be reached from hermes-box."
                    .to_owned()
            )
        )
    );
}

#[test]
fn the_mcp_servers_a_lead_started_without_on_its_worker_says_the_stored_english_where_it_cant_read_them_a_why_from_a_newer_workspace_or_none()
 {
    assert_eq!(
        notice_words(&left_out(
            json!([{ "name": "playwright", "why": "somethingNew" }])
        )),
        stored()
    );
    assert_eq!(
        notice_words(&left_out(
            json!([{ "name": "playwright", "why": "missing" }])
        )),
        stored()
    );
    assert_eq!(notice_words(&left_out(json!([]))), stored());
    let mut unreadable = left_out(json!([]));
    unreadable
        .copy
        .as_mut()
        .unwrap()
        .with
        .as_mut()
        .unwrap()
        .insert("servers".to_owned(), "not json".to_owned());
    assert_eq!(notice_words(&unreadable), stored());
}

#[test]
fn merges_on_their_way_pinned_on_the_composers_edge_says_a_notice_by_the_sentence_it_names_and_keeps_an_agents_words_as_written()
 {
    let branch = notice(
        json!({ "source": "runtime", "title": "The task ends on its branch.", "copy": { "key": "endsOnBranch" } }),
        None,
    );
    let host = notice(
        json!({
            "source": "runtime", "title": "stored title", "description": "stored description",
            "copy": { "key": "endsOnBranchHost", "with": { "host": "GitHub" } },
        }),
        None,
    );
    let agent = notice(json!({ "title": "Look at the diff." }), Some("claude-code"));
    let old = notice(
        json!({ "source": "runtime", "title": "Switched to Codex" }),
        None,
    );
    let thread = [branch, host, agent, old];
    let text: Vec<String> = blocks(&source(&thread, false))
        .iter()
        .flat_map(|block| match block {
            Block::Divider(divider) => vec![divider.text.clone()],
            Block::Turn(turn) => turn
                .parts
                .iter()
                .filter_map(|part| match part {
                    Part::Notice(notice) => Some(notice.text.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(
        text,
        [
            "The task ends on its branch.",
            "The task ends on its branch: GitHub isn't connected. Connect GitHub from the project, then open the pull request.",
            "Look at the diff.",
            "Switched to Codex",
        ]
    );
}

// The coordinator's chat drew a second Try again under what the person said, beside the failed turn's own.
#[test]
fn what_the_failed_last_turn_took_is_its_own_to_try_again_and_no_more_once_a_turn_came_since() {
    let failed = || {
        notice(
            json!({ "severity": "error", "title": "Claude Code couldn't answer." }),
            Some("claude-code"),
        )
    };
    let held = |thread: &[ThreadItem]| held_by_failed(&blocks(&source(thread, false)));
    let asked = || you_with("What is left?", queued(false));
    assert_eq!(held(&[asked(), failed()]), 0..1);
    assert_eq!(
        held(&[you("hello"), says("Hi."), asked(), failed()]),
        2..3,
        "only what was said since the turn before it"
    );
    assert!(held(&[asked(), failed(), you("and now?"), says("Two tasks.")]).is_empty());
    assert!(held(&[asked(), says("Two tasks.")]).is_empty());
}
