//! Timestamps, held to what the TypeScript answers (vectors/time.json, written by
//! packages/domain/tests/values/time.test.ts) and to what its tests say of them.

use althar_domain::*;
use serde_json::Value;

const VECTORS: &str = include_str!("vectors/time.json");

#[test]
fn writes_and_reads_as_the_typescript_does() {
    let cases: Vec<Value> = serde_json::from_str(VECTORS).expect("the vectors are JSON");
    let (mut written, mut read) = (0, 0);
    for case in &cases {
        let (name, input, output) = (
            case["name"].as_str().unwrap(),
            &case["input"],
            &case["output"],
        );
        if let Some(millis) = input["millis"].as_i64() {
            written += 1;
            let made = Timestamp::from_millis(millis);
            assert_eq!(
                made.as_ref().ok().map(Timestamp::as_str),
                output.as_str(),
                "{name}"
            );
            if let Err(refused) = made {
                assert_eq!(refused, TimestampOutOfRange { millis }, "{name}");
            }
        } else {
            read += 1;
            let text = input["text"].as_str().unwrap();
            let parsed = Timestamp::parse(text);
            assert_eq!(parsed.is_ok(), output.as_bool().unwrap(), "{name}");
            assert_eq!(
                serde_json::from_value::<Timestamp>(Value::from(text)).is_ok(),
                parsed.is_ok(),
                "{name}"
            );
            if let Ok(timestamp) = parsed {
                assert_eq!(timestamp.as_str(), text, "{name}");
            }
        }
    }
    assert!(written > 30 && read > 10);
}

#[test]
fn is_written_in_utc_with_milliseconds() {
    assert_eq!(
        Timestamp::from_millis(0).unwrap().as_str(),
        "1970-01-01T00:00:00.000Z"
    );
    assert_eq!(
        Timestamp::from_millis(90_061_001).unwrap().as_str(),
        "1970-01-02T01:01:01.001Z"
    );
}

#[test]
fn accepts_only_utc_with_milliseconds() {
    assert!(Timestamp::parse("2026-09-28T20:34:23.123Z").is_ok());
    assert!(Timestamp::parse("2026-09-28T20:34:23Z").is_err());
    assert!(Timestamp::parse("2026-09-28T21:34:23.123+01:00").is_err());
    assert!(Timestamp::parse("2026-09-28").is_err());
    let refused = "2026-09-28".parse::<Timestamp>().unwrap_err();
    assert_eq!(
        refused.to_string(),
        "`2026-09-28` isn't an instant in UTC with milliseconds, as 2026-09-28T20:34:23.123Z"
    );
}

#[test]
fn sorts_in_time_order_and_is_written_as_its_text() {
    let earlier = Timestamp::from_millis(-1).unwrap();
    let later = Timestamp::from_millis(1_790_627_663_123).unwrap();
    assert!(earlier < later);
    assert_eq!(later.to_string(), "2026-09-28T20:34:23.123Z");
    assert_eq!(format!("{later:?}"), "Timestamp(2026-09-28T20:34:23.123Z)");
    assert_eq!(
        serde_json::to_string(&later).unwrap(),
        "\"2026-09-28T20:34:23.123Z\""
    );
    assert_eq!(Timestamp::try_from("2026-09-28T20:34:23.123Z"), Ok(later));
    assert!(serde_json::from_str::<Timestamp>("1790627663123").is_err());
}
