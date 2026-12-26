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

/// A JSON text in parts: numbers, and what's between them.
#[derive(Debug)]
enum Part<'a> {
    Number(&'a str),
    Else(&'a str),
}

fn parts(text: &str) -> Vec<Part<'_>> {
    let bytes = text.as_bytes();
    let (mut parts, mut start, mut at, mut quoted) = (Vec::new(), 0, 0, false);
    while at < bytes.len() {
        match bytes[at] {
            b'\\' if quoted => at += 2,
            b'"' => {
                quoted = !quoted;
                at += 1;
            }
            b'-' | b'0'..=b'9' if !quoted => {
                parts.push(Part::Else(&text[start..at]));
                start = at;
                while at < bytes.len()
                    && matches!(bytes[at], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    at += 1;
                }
                parts.push(Part::Number(&text[start..at]));
                start = at;
            }
            _ => at += 1,
        }
    }
    parts.push(Part::Else(&text[start..]));
    parts
}

/// Whether what this client wrote is what Bun wrote, byte for byte but for how each number is spelled
/// (`1.7976931348623157e+308` is `1.7976931348623157e308` here): each number in both is read by Rust's own parser, which
/// reads every float exactly, so a number read a bit off and written back as it was read isn't the same.
fn same_text(written: &str, bun: &str) -> bool {
    let (ours, theirs) = (parts(written), parts(bun));
    ours.len() == theirs.len()
        && ours.iter().zip(&theirs).all(|pair| match pair {
            (Part::Number(ours), Part::Number(theirs)) => ours
                .parse::<f64>()
                .ok()
                .is_some_and(|ours| Ok(ours) == theirs.parse::<f64>()),
            (Part::Else(ours), Part::Else(theirs)) => ours == theirs,
            _ => false,
        })
}

#[test]
fn reads_what_encode_wire_writes_and_writes_it_back_byte_for_byte() {
    for case in fixture().wire {
        let read = wire::decode(case.text.as_bytes())
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        if !case.lossy {
            let written = String::from_utf8(wire::encode(&read).unwrap()).unwrap();
            assert!(
                same_text(&written, &case.text),
                "{} isn't written back as it came:\n  was {}\n  now {written}",
                case.name,
                case.text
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

#[test]
fn tells_a_number_spelled_otherwise_from_another_number() {
    assert!(same_text(
        "[1.7976931348623157e308,1e21,0]",
        "[1.7976931348623157e+308,1e+21,0]"
    ));
    // One a bit off, as a reader of floats that isn't exact makes it.
    assert!(!same_text("[0.9644233542973472]", "[0.9644233542973473]"));
    assert!(!same_text(r#"["a",1]"#, r#"["b",1]"#));
}

#[test]
fn reads_every_float_as_javascript_wrote_it() {
    // Floats as a person's data has them, each read and written back exactly, as JavaScript wrote it: Math.random's,
    // times in seconds with a fraction, thirds, and those at the edges of what a float holds.
    let named = [
        "floats at the edges",
        "floats as Math.random gives them",
        "times in seconds with a fraction",
        "thirds and sevenths",
    ];
    let floats: Vec<_> = fixture()
        .wire
        .into_iter()
        .filter(|case| named.contains(&case.name.as_str()))
        .collect();
    assert_eq!(floats.len(), named.len(), "the fixture's floats");
    let mut read = 0;
    for case in floats {
        let Ok(Value::Array(numbers)) = wire::decode_json(case.text.as_bytes()) else {
            panic!("{}", case.name)
        };
        let spelled = parts(&case.text).into_iter().filter_map(|part| match part {
            Part::Number(number) => Some(number),
            Part::Else(_) => None,
        });
        // The envelope's version, then each number.
        for (number, spelled) in numbers.iter().zip(spelled.skip(1)) {
            assert_eq!(
                number.as_f64(),
                Some(spelled.parse::<f64>().unwrap()),
                "{}: {spelled}",
                case.name
            );
            read += 1;
        }
    }
    assert!(read > 800, "{read} floats read");
}

/// How deep a hostile frame nests: far past any stack a reader that recursed with it would have.
const LEVELS: usize = 100_000;

/// Reads a frame's body on a thread of a thread's usual stack, 2 MiB, so one read by recursing as deep as it nests would
/// overflow it and abort the tests, where one read as the wire reads returns.
fn read_on_a_usual_stack(text: String) -> Result<Value, String> {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || wire::decode_json(text.as_bytes()).map_err(|error| error.to_string()))
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn reads_a_frame_nested_past_any_stack_without_recursing_into_it() {
    let arrays = format!("{}{}", "[".repeat(LEVELS), "]".repeat(LEVELS));
    let objects = format!("{}1{}", r#"{"a":"#.repeat(LEVELS), "}".repeat(LEVELS));
    let tagged = format!(
        "{}{}",
        r#"{"type":"array","value":["#.repeat(LEVELS),
        "]}".repeat(LEVELS)
    );
    for deep in [&arrays, &objects] {
        // Where nothing reads it, it's passed over, as wire.ts passes over what it doesn't read.
        let passed = [
            format!(r#"{{"version":1,"else":{deep},"data":null}}"#),
            format!(r#"{{"version":1,"data":{{"else":{deep},"type":"array","value":[]}}}}"#),
        ];
        for text in passed {
            assert!(read_on_a_usual_stack(text).is_ok());
        }
        // Everywhere else it's refused, and nowhere is it read as a tree.
        let refused = [
            format!(r#"{{"version":{deep},"data":null}}"#),
            format!(r#"{{"version":1,"data":{deep}}}"#),
            format!(r#"{{"version":1,"data":{{"type":{deep},"value":[]}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"undefined","value":{deep}}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"bigint","value":{deep}}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"bytes","value":{deep}}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"array","value":{deep}}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"array","value":[{deep}]}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"object","value":[[{deep},1]]}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"object","value":[["a",{deep}]]}}}}"#),
            format!(r#"{{"version":1,"data":{{"type":"object","value":[["a",1,{deep}]]}}}}"#),
        ];
        for (at, text) in refused.into_iter().enumerate() {
            assert!(read_on_a_usual_stack(text).is_err(), "place {at} is taken");
        }
    }
    // Deep as the wire says it, it is refused once past 64, as wire.ts refuses it.
    let error = read_on_a_usual_stack(format!(r#"{{"version":1,"data":{tagged}}}"#)).unwrap_err();
    assert!(error.contains("too deep"), "{error}");
}
