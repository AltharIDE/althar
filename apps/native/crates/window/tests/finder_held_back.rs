#![cfg(feature = "wip-finder")]
//! The words for a task held back (`tests/renderer/features/finder/heldBack.test.tsx`): the one case that calls only
//! the words' functions, `words for a task held back`. The board's and the task's own views, which the rest of its
//! cases render, are not ported yet.

use althar_contract::Queued;
use althar_window::shared::models::agents::{
    at_once_words, held_why_words, queued_of_words, queued_words,
};
use serde_json::json;

fn queued(value: serde_json::Value) -> Queued {
    serde_json::from_value(value).expect("a queue")
}

#[test]
fn says_it_is_held_back_until_what_frees_up_not_how_many_agents_are_busy_and_why_at_length() {
    // One at work of the person's four, memory holding the rest back.
    let pace = queued(json!({ "busy": 1, "atOnce": 1, "configured": 4 }));
    let held = queued(json!({ "busy": 1, "atOnce": 1, "configured": 4, "held": "memory" }));
    let cpu = queued(json!({ "busy": 1, "atOnce": 1, "configured": 4, "held": "cpu" }));
    assert_eq!(queued_words(&pace), "Waiting · 1 agent busy");
    assert_eq!(queued_words(&held), "Held back until memory frees up");
    assert_eq!(queued_words(&cpu), "Held back until the CPU frees up");
    assert_eq!(held_why_words(&pace, None), None);
    assert_eq!(
        held_why_words(&held, Some("This Mac")).as_deref(),
        Some("This Mac lets 1 agent work at a time, of your 4, until memory frees up.")
    );
    assert_eq!(
        held_why_words(
            &queued(json!({ "busy": 2, "atOnce": 2, "held": "cpu" })),
            Some("This Mac")
        )
        .as_deref(),
        Some("This Mac lets 2 agents work at a time, until the CPU frees up.")
    );
    assert_eq!(at_once_words(&held), "1 of 4 at a time");
    assert_eq!(
        at_once_words(&queued(json!({ "busy": 1, "atOnce": 1 }))),
        "1 at a time"
    );
    assert_eq!(
        queued_of_words(2.0, &held),
        "2 waiting · held back until memory frees up"
    );
    assert_eq!(queued_of_words(1.0, &pace), "Waiting · 1 agent busy");
}
