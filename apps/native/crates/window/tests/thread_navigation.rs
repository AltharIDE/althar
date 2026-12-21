//! `tests/renderer/shared/thread/threadNavigation.test.ts`, ported (it tests `virtual.ts`' `holdsItem` and `stopOf`; the
//! case that builds a cyclic object has no counterpart in a `serde_json::Value`, which can't loop).

use althar_window::shared::thread::r#virtual::{Stop, holds_item, stop_of};
use serde_json::{Value, json};

fn stopped(prompt: &str, reply: &str) -> Option<Stop> {
    Some(Stop {
        prompt: prompt.into(),
        reply: reply.into(),
    })
}

fn stop(blocks: &Value, index: usize) -> Option<Stop> {
    stop_of(blocks.as_array().unwrap(), index)
}

#[test]
fn finds_an_undrawn_message_or_report_inside_a_task_round_without_matching_unrelated_text() {
    let block = json!({ "id": "round", "steps": [{ "parts": [null, "report", { "result": { "id": "report" } }] }] });
    assert!(holds_item(&block, "round", 0));
    assert!(holds_item(&block, "report", 0));
    assert!(!holds_item(&block, "missing", 0));
    assert!(!holds_item(
        &json!({ "text": "report", "count": 1 }),
        "report",
        0
    ));
}

#[test]
fn bounds_searching_a_damaged_or_cyclic_block_and_still_finds_normally_nested_work() {
    let mut block = json!({ "id": "message" });
    for _ in 0..8 {
        block = json!({ "result": block });
    }
    assert!(holds_item(&block, "message", 0));
    assert!(!holds_item(&json!({ "result": block }), "message", 0));
    for invalid in [json!(null), json!(1), json!("message"), json!(true)] {
        assert!(!holds_item(&invalid, "message", 0));
    }
}

#[test]
fn only_offers_delivered_messages_as_navigator_stops_including_the_final_message_with_no_answer_yet()
 {
    let blocks = json!([{ "kind": "you", "text": "Waiting", "delivery": "queued" }, { "kind": "turn" }, { "kind": "you", "text": "  Ship\n this  " }]);
    assert_eq!(stop(&blocks, 0), None);
    assert_eq!(stop(&blocks, 1), None);
    assert_eq!(stop(&blocks, 99), None);
    assert_eq!(stop(&blocks, 2), stopped("Ship this", ""));
    assert_eq!(stop(&json!([{ "kind": "you" }]), 0), stopped("", ""));
}

#[test]
fn previews_the_answers_words_leaving_tool_calls_and_missing_text_out_of_the_navigator() {
    let blocks = json!([
        { "kind": "you", "text": "Review the work" },
        { "kind": "turn", "said": [
            { "kind": "tool_call", "text": "private tool details" },
            { "kind": "message", "text": "  Reviewed\n the" },
            { "kind": "message" },
            { "kind": "message", "text": "work. " },
        ] },
    ]);
    assert_eq!(
        stop(&blocks, 0),
        stopped("Review the work", "Reviewed the work.")
    );
    assert_eq!(
        stop(&json!([{ "kind": "you" }, { "kind": "turn" }]), 0).map(|stop| stop.reply),
        Some(String::new())
    );
}

#[test]
fn previews_the_latest_available_round_answer() {
    let answers = [
        (
            json!({ "kind": "round", "result": { "text": "Done" }, "ack": { "text": "Starting" }, "writing": { "text": "Working" } }),
            "Done",
        ),
        (
            json!({ "kind": "round", "result": null, "ack": { "text": "Starting" }, "writing": { "text": "Working" } }),
            "Starting",
        ),
        (
            json!({ "kind": "round", "ack": null, "writing": { "text": " Working\nnow " } }),
            "Working now",
        ),
        (json!({ "kind": "round" }), ""),
        (
            json!({ "kind": "notice", "text": "A notice is not an answer" }),
            "",
        ),
    ];
    for (answer, words) in answers {
        let blocks = json!([{ "kind": "you", "text": "Build it" }, answer]);
        assert_eq!(
            stop(&blocks, 0).map(|stop| stop.reply),
            Some(words.to_owned())
        );
    }
}

#[test]
fn bounds_both_previews_so_a_large_remote_transcript_does_not_fill_the_navigation_panel() {
    let long = "x".repeat(1000);
    let blocks =
        json!([{ "kind": "you", "text": long }, { "kind": "round", "result": { "text": long } }]);
    assert_eq!(
        stop(&blocks, 0),
        stopped(&"x".repeat(280), &"x".repeat(280))
    );
}
