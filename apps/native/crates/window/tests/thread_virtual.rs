//! `tests/renderer/shared/thread/virtual.test.ts`, ported. Blocks are read as data, so the one case that builds a cyclic
//! object (a JS reference loop) has no counterpart: a `serde_json::Value` can't loop, and the depth bound it checks is
//! covered by the nested case.

use althar_window::shared::thread::r#virtual::{Stop, holds_item, stop_of};
use serde_json::{Value, json};

#[test]
fn finds_undrawn_messages_and_reports_inside_rounds_steps_and_settling_reviews_by_identity() {
    let block = json!({ "id": "round", "work": [{ "steps": [{ "parts": [null, "text", { "id": "report" }] }] }], "settling": { "id": "review" } });
    for id in ["round", "report", "review"] {
        assert!(holds_item(&block, id, 0));
    }
    assert!(!holds_item(&block, "absent", 0));
    assert!(!holds_item(
        &json!({ "text": "report", "missing": null }),
        "report",
        0
    ));
    for value in [json!(null), json!("report"), json!(1), json!(false)] {
        assert!(!holds_item(&value, "report", 0));
    }
}

#[test]
fn bounds_traversal_of_deeply_nested_or_cyclic_metadata_without_losing_items_at_the_supported_depth()
 {
    fn nest(count: usize) -> Value {
        if count == 0 {
            json!({ "id": "deep" })
        } else {
            json!({ "child": nest(count - 1) })
        }
    }
    assert!(holds_item(&nest(8), "deep", 0));
    assert!(!holds_item(&nest(9), "deep", 0));
}

fn stop(blocks: Value, index: usize) -> Option<Stop> {
    stop_of(blocks.as_array().unwrap(), index)
}

fn stopped(prompt: &str, reply: &str) -> Option<Stop> {
    Some(Stop {
        prompt: prompt.into(),
        reply: reply.into(),
    })
}

#[test]
fn makes_navigator_stops_only_for_delivered_person_messages() {
    assert_eq!(stop(json!([]), 0), None);
    assert_eq!(stop(json!([{ "kind": "turn" }]), 0), None);
    assert_eq!(
        stop(
            json!([{ "kind": "you", "delivery": "queued", "text": "Later" }]),
            0
        ),
        None
    );
    assert_eq!(stop(json!([{ "kind": "you" }]), 0), stopped("", ""));
    assert_eq!(
        stop(
            json!([{ "kind": "you", "text": "  Find\n the\tchange  " }]),
            0
        ),
        stopped("Find the change", "")
    );
}

#[test]
fn previews_only_answer_messages_in_a_turn_normalizes_whitespace_and_caps_both_previews() {
    let second = "second ".repeat(100);
    let got = stop(
        json!([
            { "kind": "you", "text": "x".repeat(300) },
            { "kind": "turn", "said": [
                { "kind": "tool", "text": "private" },
                { "kind": "message" },
                { "kind": "message", "text": " First\n answer " },
                { "kind": "message", "text": second },
            ] },
        ]),
        0,
    );
    let reply: String = format!("First answer {second}")
        .trim()
        .chars()
        .take(280)
        .collect();
    assert_eq!(got, stopped(&"x".repeat(280), &reply));
    assert_eq!(
        stop(json!([{ "kind": "you" }, { "kind": "turn" }]), 0),
        stopped("", "")
    );
}

#[test]
fn prefers_a_rounds_final_result_then_acknowledgement_then_live_writing() {
    let you = json!({ "kind": "you", "text": "Run it" });
    let cases = [
        (
            json!({ "kind": "round", "result": { "text": " Done " }, "ack": { "text": "Starting" }, "writing": { "text": "Working" } }),
            "Done",
        ),
        (
            json!({ "kind": "round", "ack": { "text": " Starting " }, "writing": { "text": "Working" } }),
            "Starting",
        ),
        (
            json!({ "kind": "round", "writing": { "text": " Working " } }),
            "Working",
        ),
        (json!({ "kind": "round" }), ""),
        (json!({ "kind": "system", "text": "No answer" }), ""),
    ];
    for (round, reply) in cases {
        assert_eq!(
            stop(json!([you.clone(), round]), 0),
            stopped("Run it", reply)
        );
    }
}
