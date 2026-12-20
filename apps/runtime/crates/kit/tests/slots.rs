//! An automation's slots held to what the TypeScript works out (tests/vectors/slots.json, written by
//! packages/runtime/tests/kit/time/slotVectors.test.ts with `ALTHAR_WRITE_VECTORS=1`): around every daylight-saving
//! change from 2025 to 2027 in zones that move by an hour or half of one, in either hemisphere, and in zones that don't
//! move, names read as an offset or as UTC, the stagger of a spread of ids, and the local time in words.

use althar_kit::time::{
    Slot, TimedSchedule, Zone, instant_of, last_come, local_of, local_time_words, next_to_come,
    slot_after, slot_at_or_before, stagger_of, window_of,
};
use serde_json::{Value, json};

const VECTORS: &str = include_str!("vectors/slots.json");

/// Every function of the slots, for one case, as the vectors' `output` has them.
fn answers(input: &Value) -> Value {
    let zone = Zone::named(input["zone"].as_str().expect("a zone's name"));
    let schedule: TimedSchedule =
        serde_json::from_value(input["schedule"].clone()).expect("a timed schedule");
    let local: Slot = input["local"]
        .as_str()
        .expect("a slot")
        .parse()
        .expect("a slot");
    let now = input["now"].as_i64().expect("an instant");
    let stagger = input["stagger"].as_i64().expect("a stagger");
    json!({
        "instantOf": instant_of(local, &zone),
        "localOf": local_of(now, &zone),
        "slotAfter": slot_after(&schedule, local),
        "slotAtOrBefore": slot_at_or_before(&schedule, local),
        "lastCome": last_come(&schedule, now, &zone, 0),
        "nextToCome": next_to_come(&schedule, now, &zone, 0),
        "lastComeStaggered": last_come(&schedule, now, &zone, stagger),
        "nextToComeStaggered": next_to_come(&schedule, now, &zone, stagger),
        "windowOf": window_of(&schedule, slot_at_or_before(&schedule, local), &zone),
    })
}

#[test]
fn works_out_every_slot_as_the_typescript_does() {
    let cases: Vec<Value> = serde_json::from_str(VECTORS).expect("the vectors are JSON");
    let mut failures = Vec::new();
    let mut transitions = 0;
    for case in &cases {
        let name = case["name"].as_str().expect("each case has a name");
        let (input, output) = (&case["input"], &case["output"]);
        let answer = if name.starts_with("stagger/") {
            json!(stagger_of(input.as_str().expect("an id")))
        } else if name.starts_with("words/") {
            let at = input["at"].as_i64().expect("an instant");
            json!(local_time_words(
                at,
                &Zone::named(input["zone"].as_str().expect("a zone's name"))
            ))
        } else {
            transitions += usize::from(!name.contains("/any/"));
            answers(input)
        };
        if &answer != output {
            failures.push(format!(
                "{name}\n  input:      {input}\n  TypeScript: {output}\n  Rust:       {answer}"
            ));
        }
    }
    // Four zones, each changing twice a year for three years, 63 cases about each change.
    assert!(
        transitions >= 4 * 6 * 63,
        "the vectors hold every change: only {transitions} cases about them"
    );
    assert!(
        failures.is_empty(),
        "{} of {} cases differ from the TypeScript:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
