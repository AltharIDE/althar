//! A word that comes in on a thread makes the round its lead is at work in again, on a task's, or the turn running, on a
//! coordinator's, and no other: that one comes out as the whole thread made again has it, whatever is written and wherever
//! it stands in it.

mod thread_fixtures;

use std::rc::Rc;

use althar_contract::ThreadItem;
use althar_window::shared::items::model::id_of;
use althar_window::shared::thread::blocks::{
    Block, Streaming, ThreadSource, TurnAtWork, blocks_at_work, with_turn,
};
use althar_window::shared::thread::model::{Streamed, StreamedKind};
use althar_window::shared::thread::rounds::{
    RoundAtWork, RoundBlock, rounds_at_work, with_at_work,
};
use althar_window::shared::thread::writing::AtWork;
use serde_json::json;
use thread_fixtures::*;

const NEW: &str = "not-read-yet";

fn streams(id: &str, kind: StreamedKind, text: &str) -> Streaming {
    Streaming::from([(
        id.to_owned(),
        Streamed {
            kind,
            agent_id: "claude-code".to_owned(),
            text: text.to_owned(),
            sequence: 90.0,
            at: at_min(31),
        },
    )])
}

fn made(thread: &[ThreadItem], streaming: &Streaming) -> (Vec<RoundBlock>, Option<RoundAtWork>) {
    let source = ThreadSource {
        items: thread,
        turn_running: true,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    };
    rounds_at_work(&source, streaming, &|_| "just now".to_owned(), &at_min(32))
}

/// Ten asks, each with its work, its report and its answer, before the one its lead is at work on.
fn long_thread() -> Vec<ThreadItem> {
    let mut thread = Vec::new();
    for at in 0..10 {
        thread.extend([
            when(&you("Add another"), at * 3),
            when(&says("On it."), at * 3),
            when(
                &tool(json!({ "title": "Edit retry.ts", "toolKind": "edit" })),
                at * 3 + 1,
            ),
            when(
                &step(json!({ "step": "implement", "summary": "Added it." })),
                at * 3 + 2,
            ),
            when(&says("Added it."), at * 3 + 2),
        ]);
    }
    thread.push(when(&you("And one more"), 30));
    thread
}

/// The rounds at work a word may come in on: what comes after the last ask.
fn at_work() -> Vec<(&'static str, Vec<ThreadItem>)> {
    let edit = || {
        when(
            &tool(json!({ "title": "Edit retry.ts", "toolKind": "edit" })),
            30,
        )
    };
    let report = || {
        when(
            &step(json!({ "step": "implement", "summary": "Done." })),
            30,
        )
    };
    vec![
        ("nothing yet", vec![]),
        ("a thought", vec![when(&thinks("Where is it kept?"), 30)]),
        ("an acknowledgement", vec![when(&says("On it."), 30)]),
        ("work", vec![when(&says("On it."), 30), edit()]),
        (
            "a report",
            vec![when(&says("On it."), 30), edit(), report()],
        ),
        ("a report with nothing over it", vec![report()]),
        (
            "pictures and an aside",
            vec![
                edit(),
                when(
                    &setup(
                        json!({ "ended": { "at": at_min(30), "code": 0, "timedOut": false, "stopped": false, "last": null } }),
                    ),
                    30,
                ),
            ],
        ),
    ]
}

#[test]
fn a_word_that_comes_in_makes_the_round_at_work_as_the_whole_thread_made_again_has_it() {
    let texts = [
        "So",
        "So it",
        "So it **is",
        "So it **is** kept.\n\n| A | B |\n|---|---|",
        "So it **is** kept.\n\n- one",
    ];
    for (shape, after) in at_work() {
        for kind in [StreamedKind::AgentMessage, StreamedKind::AgentThought] {
            for stored in [false, true] {
                let mut thread = long_thread();
                thread.extend(after.clone());
                let mut id = NEW.to_owned();
                if stored {
                    let item = match kind {
                        StreamedKind::AgentMessage => says("So"),
                        StreamedKind::AgentThought => thinks("So"),
                    };
                    let item = when(&item, 31);
                    id = id_of(&item).to_owned();
                    thread.push(item);
                }
                let (was, at_work) = made(&thread, &streams(&id, kind, texts[0]));
                let mut at_work = at_work.unwrap_or_else(|| panic!("{shape}: a round at work"));
                for words in texts
                    .windows(2)
                    .filter(|words| words[1].len() >= words[0].len())
                {
                    assert!(
                        at_work.hear(&id, words[0], words[1]),
                        "{shape}, {kind:?}: {words:?}"
                    );
                    let (whole, _) = made(&thread, &streams(&id, kind, words[1]));
                    let again = at_work.made(&at_min(32));
                    assert_eq!(whole.len(), was.len());
                    for (now, was) in whole.iter().zip(&was) {
                        match now.as_round() {
                            Some(round) if round.id == again.id => {
                                assert_eq!(*round, again, "{shape}, {kind:?}")
                            }
                            _ => assert_eq!(now, was, "{shape}: another block moved"),
                        }
                    }
                    assert!(whole.iter().any(|block| block.as_round() == Some(&again)));
                }
            }
        }
    }
}

#[test]
fn a_word_that_comes_in_makes_one_round_of_many_again() {
    let thread = long_thread();
    let (blocks, at_work) = made(&thread, &streams(NEW, StreamedKind::AgentMessage, "So"));
    let was: Vec<Rc<RoundBlock>> = blocks.into_iter().map(Rc::new).collect();
    assert!(
        was.iter()
            .filter(|block| block.as_round().is_some())
            .count()
            > 10
    );
    let mut at_work = at_work.unwrap();
    assert!(at_work.hear(NEW, "So", "So it is"));
    let (at, now) = with_at_work(&was, Box::new(at_work.made(&at_min(32)))).unwrap();
    let again: Vec<usize> = (0..now.len())
        .filter(|&at| !Rc::ptr_eq(&now[at], &was[at]))
        .collect();
    assert_eq!(again, [at]);
    let writing = now[at].as_round().unwrap().writing.as_ref().unwrap();
    assert_eq!(writing.text, "So it is");
}

#[test]
fn what_may_change_more_of_the_thread_than_the_words_of_its_round_isnt_put_in_it() {
    let thread = long_thread();
    let heard = |was: &str| {
        made(&thread, &streams(NEW, StreamedKind::AgentMessage, was))
            .1
            .unwrap()
    };
    // Its first word: a round holds only what a person could see.
    assert!(!heard(" ").hear(NEW, " ", "So"));
    assert!(!heard("So").hear(NEW, "So", " "));
    // Words that aren't the round's, or that it didn't show.
    assert!(!heard("So").hear("another", "So", "So it"));
    assert!(!heard("So").hear(NEW, "Then", "Then it"));
    // Said anew, shorter than it was: the store's may stand instead.
    assert!(!heard("So it is").hear(NEW, "So it is", "So"));
}

#[test]
fn a_thread_with_no_turn_at_work_has_no_round_to_make_again() {
    let thread = long_thread();
    let source = ThreadSource {
        items: &thread[..thread.len() - 1],
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    };
    let (_, at_work) = rounds_at_work(
        &source,
        &Streaming::new(),
        &|_| "just now".to_owned(),
        &at_min(60),
    );
    assert!(at_work.is_none());
}

/// The same thread as a coordinator's, in blocks.
fn turns(thread: &[ThreadItem], streaming: &Streaming) -> (Vec<Block>, Option<TurnAtWork>) {
    let source = ThreadSource {
        items: thread,
        turn_running: true,
        ..ThreadSource::default()
    };
    let ago = |_: &str| "just now".to_owned();
    blocks_at_work(&source, streaming, &ago, &at_min(32))
}

#[test]
fn a_word_that_comes_in_makes_the_coordinators_turn_as_the_whole_thread_made_again_has_it() {
    // The last is long enough to be the answer, over whose work it folds.
    let long = format!("So it **is** kept. {}", "And here is why. ".repeat(30));
    let texts = [
        "So",
        "So it **is** kept.",
        "So it **is** kept.\n\n- one",
        &long,
    ];
    let mut answering = 0;
    for (shape, after) in at_work() {
        for kind in [StreamedKind::AgentMessage, StreamedKind::AgentThought] {
            for stored in [false, true] {
                let mut thread = long_thread();
                thread.extend(after.clone());
                let mut id = NEW.to_owned();
                if stored {
                    let item = match kind {
                        StreamedKind::AgentMessage => says("So"),
                        StreamedKind::AgentThought => thinks("So"),
                    };
                    let item = when(&item, 31);
                    id = id_of(&item).to_owned();
                    thread.push(item);
                }
                let (was, at_work) = turns(&thread, &streams(&id, kind, texts[0]));
                let was: Vec<Rc<Block>> = was.into_iter().map(Rc::new).collect();
                let mut at_work = at_work.unwrap_or_else(|| panic!("{shape}: a turn running"));
                for words in texts.windows(2) {
                    assert!(at_work.hear(&id, words[0], words[1]), "{shape}, {kind:?}");
                    let (whole, _) = turns(&thread, &streams(&id, kind, words[1]));
                    let again = at_work.made(&at_min(32));
                    answering += usize::from(again.answering);
                    let (at, now) = with_turn(&was, again).expect("the turn is there");
                    assert_eq!(whole.len(), now.len());
                    for (place, (whole, now)) in whole.iter().zip(&now).enumerate() {
                        assert_eq!(whole, &**now, "{shape}, {kind:?}, stored {stored}: {place}");
                        assert_eq!(Rc::ptr_eq(now, &was[place]), place != at);
                    }
                }
            }
        }
    }
    assert!(answering > 0);
}
