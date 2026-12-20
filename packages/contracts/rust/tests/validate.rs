//! What a payload is checked against, as Effect's schema checks it and says why (the runtime's protocol holds the
//! server's answers to Effect's own in `apps/runtime/crates/protocol/tests/frames.rs`).

use althar_wire::generated::patterns::PATTERNS;
use althar_wire::generated::{GetThreadPayload, areas};
use althar_wire::server::decode;
use althar_wire::validate::check;
use althar_wire::{Invalid, NoPayload, Validate};
use serde_json::json;

#[test]
fn compiles_every_pattern_as_javascript_reads_it() {
    for pattern in PATTERNS {
        // Each is anchored: a text of none of its letters never matches.
        assert!(!pattern.is_match("!"), "{}", pattern.source());
    }
    assert!(PATTERNS[0].is_match(&format!("wrk_{}", "a".repeat(32))));
    assert!(!PATTERNS[0].is_match(&format!("wrk_{}", "A".repeat(32))));
    assert!(!PATTERNS[0].is_match(&format!("wrk_{}\n", "a".repeat(32))));
}

#[test]
fn says_why_a_payload_fails_where_in_it() {
    let refused = decode::<GetThreadPayload>(json!({ "threadId": "t", "limit": 501 })).unwrap_err();
    assert_eq!(
        refused,
        "Expected a value between 0 and 500\n  at [\"limit\"]"
    );
    assert!(decode::<GetThreadPayload>(json!({ "threadId": "t", "limit": 500 })).is_ok());
    let nested = Invalid::new("Expected a value with a length of at most 1")
        .in_index(1)
        .in_key("b")
        .in_key("a");
    assert_eq!(
        nested.to_string(),
        "Expected a value with a length of at most 1\n  at [\"a\"][\"b\"][1]"
    );
}

#[test]
fn counts_a_texts_length_in_utf16_units_as_javascript_does() {
    assert!(check::max_length("😀", 2, "too long").is_ok());
    assert!(check::max_length("😀😀", 3, "too long").is_err());
    assert!(check::min_length("é", 1, "too short").is_ok());
}

#[test]
fn takes_anything_but_null_where_a_call_takes_nothing() {
    assert_eq!(
        NoPayload::admits(&json!(null)).unwrap_err().to_string(),
        "Expected object"
    );
    assert!(decode::<NoPayload>(json!({ "more": 1 })).is_ok());
    assert_eq!(
        decode::<GetThreadPayload>(json!(null)).unwrap_err(),
        "Expected object"
    );
}

#[test]
fn checks_every_calls_payload_by_its_name() {
    assert_eq!(
        areas::check("GetThread", json!({ "threadId": "t" })),
        Some(Ok(()))
    );
    assert!(matches!(
        areas::check("GetThread", json!({ "threadId": "t", "limit": -1 })),
        Some(Err(_))
    ));
    assert_eq!(areas::check("Teleport", json!({})), None);
}
