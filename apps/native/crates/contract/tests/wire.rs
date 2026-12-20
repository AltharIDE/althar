//! The wire's JSON, held to what the contract's own `encodeWire` and `decodeWire` do (tests/fixtures/wire.json, written by
//! apps/native/scripts/contractFixtures.ts): what it writes is read and written back byte for byte, what this client
//! writes is what it would write, and what it refuses is refused here too.

use althar_contract::wire::{self, Wire};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Fixture {
    wire: Vec<Written>,
    sent: Vec<Sent>,
    refused: Vec<Refused>,
}

#[derive(Deserialize)]
struct Written {
    name: String,
    text: String,
    json: Value,
    #[serde(default)]
    lossy: bool,
}

#[derive(Deserialize)]
struct Sent {
    name: String,
    json: Value,
    text: String,
}

#[derive(Deserialize)]
struct Refused {
    name: String,
    text: String,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("fixtures/wire.json")).expect("wire.json reads")
}

#[test]
fn reads_what_encode_wire_writes_and_writes_it_back_byte_for_byte() {
    for case in fixture().wire {
        let read = wire::decode(case.text.as_bytes())
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        if !case.lossy {
            let written = String::from_utf8(wire::encode(&read).unwrap()).unwrap();
            assert_eq!(
                written, case.text,
                "{} isn't written back as it came",
                case.name
            );
        }
        let plain = wire::decode_json(case.text.as_bytes()).unwrap();
        assert_eq!(plain, case.json, "{} reads as other JSON", case.name);
    }
}

#[test]
fn writes_a_payload_as_encode_wire_does() {
    for case in fixture().sent {
        let written = String::from_utf8(wire::encode_json(&case.json).unwrap()).unwrap();
        assert_eq!(written, case.text, "{} is written otherwise", case.name);
        assert_eq!(
            wire::decode_json(written.as_bytes()).unwrap(),
            case.json,
            "{} doesn't read back",
            case.name
        );
    }
}

#[test]
fn refuses_what_decode_wire_refuses() {
    for case in fixture().refused {
        assert!(
            wire::decode(case.text.as_bytes()).is_err(),
            "{} is taken",
            case.name
        );
    }
}

#[test]
fn keeps_what_json_lacks_apart() {
    let read = wire::decode(
        br#"{"version":1,"data":{"type":"array","value":[{"type":"undefined","value":null},null,{"type":"bigint","value":"-12"},{"type":"bytes","value":"AQI="}]}}"#,
    )
    .unwrap();
    assert_eq!(
        read,
        Wire::Array(vec![
            Wire::Undefined,
            Wire::Null,
            Wire::BigInt("-12".into()),
            Wire::Bytes(vec![1, 2])
        ])
    );
    assert_eq!(read.into_json(), json!([null, null, "-12", "AQI="]));
}

#[test]
fn reads_the_envelope_whatever_its_order_and_whatever_else_it_says() {
    let read =
        wire::decode_json(br#"{"data":{"type":"array","value":[0]},"version":1,"extra":true}"#)
            .unwrap();
    assert_eq!(read, json!([0]));
}

#[test]
fn refuses_a_value_said_before_its_type() {
    // JSON.stringify writes `type` first, so a value read as it comes is read as what it is.
    assert!(wire::decode(br#"{"version":1,"data":{"value":[1],"type":"array"}}"#).is_err());
}

#[test]
fn refuses_a_message_of_more_values_than_the_wire_takes() {
    let many = |count: usize| {
        let items = vec!["0"; count].join(",");
        format!(r#"{{"version":1,"data":{{"type":"array","value":[{items}]}}}}"#)
    };
    // The array is a value too: a million in all is taken, one more refused.
    assert!(wire::decode(many(999_999).as_bytes()).is_ok());
    assert!(wire::decode(many(1_000_000).as_bytes()).is_err());
    let too_many = Value::Array(vec![Value::Null; 1_000_000]);
    assert!(wire::encode_json(&too_many).is_err());
}

#[test]
fn mends_only_lone_surrogates() {
    let text = r#""a \ud83d\ude80 b \ud83d c \ude80 d \\ud83d e \u00e9""#;
    let mended = wire::mended(text.as_bytes());
    assert_eq!(
        std::str::from_utf8(&mended).unwrap(),
        r#""a \ud83d\ude80 b \ufffd c \ufffd d \\ud83d e \u00e9""#
    );
    let read: String = serde_json::from_slice(&mended).unwrap();
    assert_eq!(read, "a 🚀 b \u{fffd} c \u{fffd} d \\ud83d e é");
    // Nothing to mend, nothing copied.
    assert!(matches!(
        wire::mended(br#""plain""#),
        std::borrow::Cow::Borrowed(_)
    ));
}
