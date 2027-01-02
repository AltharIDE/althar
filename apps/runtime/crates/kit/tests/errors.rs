//! The error codes held to what the contract's TypeScript writes and reads (tests/vectors/codes.json, written by
//! packages/runtime/tests/kit/errors/codeVectors.test.ts with `ALTHAR_WRITE_VECTORS=1`): each code read and written
//! back to the same text, byte for byte, keys in the contract's order; what a client makes of one it can read only in
//! part; and `last_line`.

use althar_kit::errors::{ErrorCode, last_line};
use serde_json::Value;

const VECTORS: &str = include_str!("vectors/codes.json");

/// What a client makes of a code: the tag it reads (none where it refuses the code), the text it writes back (none
/// where it won't send what it read), and the tag it hears in an error. The vectors' `output`, as the Rust answers.
fn told(input: &Value) -> Value {
    let read = serde_json::from_value::<ErrorCode>(input.clone()).ok();
    let text = read
        .as_ref()
        .and_then(|code| serde_json::to_string(code).ok());
    serde_json::json!({
        "read": read.as_ref().map(ErrorCode::tag),
        "text": text,
        "heard": ErrorCode::heard(input.clone()).tag(),
    })
}

#[test]
fn reads_and_writes_every_code_as_the_contract_does() {
    let cases: Vec<Value> = serde_json::from_str(VECTORS).expect("the vectors are JSON");
    let mut failures = Vec::new();
    let mut codes = 0;
    for case in &cases {
        let name = case["name"].as_str().expect("each case has a name");
        let (input, output) = (&case["input"], &case["output"]);
        let answer = if name.starts_with("lastLine/") {
            Value::from(last_line(input.as_str().expect("lastLine reads text")))
        } else {
            codes += 1;
            told(input)
        };
        if &answer != output {
            failures.push(format!(
                "{name}\n  input:      {input}\n  TypeScript: {output}\n  Rust:       {answer}"
            ));
        }
    }
    assert!(codes > 500, "the vectors hold every code: only {codes}");
    assert!(
        failures.is_empty(),
        "{} of {} cases differ from the TypeScript:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
