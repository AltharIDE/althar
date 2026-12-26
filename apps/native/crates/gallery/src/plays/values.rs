//! Values compared as expect's `toEqual` and `toHaveBeenCalledWith` compare them: a script's value, with expect's
//! asymmetric matchers as placeholders (`{ "$anything": true }`, `{ "$objectContaining": … }`), against what a story's
//! handler was called with, as the gallery records it (JSON). A property or argument JavaScript leaves `undefined` is
//! `null` once recorded, so the two are one here.

use serde_json::Value;

use super::script::pattern_of;

/// Whether `actual` is what `expected` says.
pub fn equals(expected: &Value, actual: &Value) -> bool {
    if let Value::Object(object) = expected
        && let Some((first, said)) = object.iter().next()
        && first.starts_with('$')
    {
        return placeholder(first, said, object, actual);
    }
    match (expected, actual) {
        (Value::Array(expected), Value::Array(actual)) => {
            expected.len() == actual.len()
                && expected
                    .iter()
                    .zip(actual)
                    .all(|(expected, actual)| equals(expected, actual))
        }
        (Value::Object(expected), Value::Object(actual)) => {
            let null = Value::Null;
            expected
                .iter()
                .all(|(key, value)| equals(value, actual.get(key).unwrap_or(&null)))
                && actual
                    .iter()
                    .all(|(key, value)| expected.contains_key(key) || value.is_null())
        }
        (Value::Number(expected), Value::Number(actual)) => expected.as_f64() == actual.as_f64(),
        (expected, actual) => expected == actual,
    }
}

/// Whether a call's arguments are what `expected` lists: an argument JavaScript would leave out, recorded as `null`
/// at the end, isn't one.
pub fn arguments(expected: &[Value], actual: &[Value]) -> bool {
    let mut actual = actual;
    while actual.len() > expected.len() && actual.last().is_some_and(Value::is_null) {
        actual = &actual[..actual.len() - 1];
    }
    actual.len() == expected.len()
        && expected
            .iter()
            .zip(actual)
            .all(|(expected, actual)| equals(expected, actual))
}

fn placeholder(
    kind: &str,
    said: &Value,
    object: &serde_json::Map<String, Value>,
    actual: &Value,
) -> bool {
    let text = || said.as_str().unwrap_or_default();
    match kind {
        "$anything" => !actual.is_null(),
        "$any" => match text() {
            "String" => actual.is_string(),
            "Number" => actual.is_number(),
            "Boolean" => actual.is_boolean(),
            "Array" => actual.is_array(),
            "Object" => actual.is_object() || actual.is_array(),
            "Date" => actual
                .as_str()
                .is_some_and(|date| date.parse::<jiff::Timestamp>().is_ok()),
            // A function passed as an argument can't be recorded; what took its place stands for it.
            "Function" => true,
            _ => false,
        },
        "$objectContaining" => match (said, actual) {
            (Value::Object(expected), Value::Object(actual)) => expected
                .iter()
                .all(|(key, value)| equals(value, actual.get(key).unwrap_or(&Value::Null))),
            _ => false,
        },
        "$arrayContaining" => match (said, actual) {
            (Value::Array(expected), Value::Array(actual)) => expected
                .iter()
                .all(|expected| actual.iter().any(|actual| equals(expected, actual))),
            _ => false,
        },
        "$stringContaining" => actual
            .as_str()
            .is_some_and(|actual| actual.contains(text())),
        "$stringMatching" => {
            let pattern = match said {
                Value::String(source) => pattern_of(source, ""),
                Value::Object(pattern) => pattern_of(
                    pattern
                        .get("regexp")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    pattern
                        .get("flags")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                ),
                _ => return false,
            };
            pattern.is_ok_and(|pattern| {
                actual
                    .as_str()
                    .is_some_and(|actual| pattern.is_match(actual))
            })
        }
        "$undefined" => actual.is_null(),
        // JSON has no Infinity or NaN: recorded, they are null.
        "$number" => actual.is_null() || actual.as_f64().is_some_and(|n| !n.is_finite()),
        "$date" => match (said.as_str(), actual.as_str()) {
            (Some(expected), Some(actual)) => {
                match (
                    expected.parse::<jiff::Timestamp>(),
                    actual.parse::<jiff::Timestamp>(),
                ) {
                    (Ok(expected), Ok(actual)) => expected == actual,
                    _ => expected == actual,
                }
            }
            (None, actual) => actual.is_none(),
            _ => false,
        },
        "$fn" => true,
        "$set" | "$map" | "$object" => equals(said, actual),
        "$file" => actual.get("name").and_then(Value::as_str) == Some(text()),
        _ => *actual == Value::Object(object.clone()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{arguments, equals};

    #[test]
    fn compares_as_expect_does() {
        assert!(equals(
            &json!({ "a": 1, "b": [true] }),
            &json!({ "b": [true], "a": 1.0 })
        ));
        assert!(!equals(&json!([1, 2]), &json!([1])));
        assert!(equals(&json!({ "a": 1 }), &json!({ "a": 1, "b": null })));
        assert!(equals(&json!({ "$anything": true }), &json!("x")));
        assert!(!equals(&json!({ "$anything": true }), &json!(null)));
        assert!(equals(&json!({ "$any": "String" }), &json!("x")));
        assert!(equals(
            &json!({ "$objectContaining": { "id": "t1" } }),
            &json!({ "id": "t1", "title": "Fix" })
        ));
        assert!(equals(
            &json!({ "$arrayContaining": [2] }),
            &json!([1, 2, 3])
        ));
        assert!(equals(
            &json!({ "$stringContaining": "pull" }),
            &json!("a pull request")
        ));
        assert!(equals(
            &json!({ "$stringMatching": { "regexp": "^PR \\d+$" } }),
            &json!("PR 12")
        ));
        assert!(equals(
            &json!({ "$date": "2026-12-10T00:00:00.000Z" }),
            &json!("2026-12-10T00:00:00Z")
        ));
    }

    #[test]
    fn leaves_out_trailing_arguments_javascript_wouldnt_pass() {
        assert!(arguments(&[json!("a")], &[json!("a"), json!(null)]));
        assert!(!arguments(&[json!("a")], &[json!("a"), json!(false)]));
        assert!(arguments(&[], &[]));
    }
}
