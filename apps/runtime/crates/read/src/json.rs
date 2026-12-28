//! What the store keeps as JSON (snapshots, payloads): what it holds, or nothing where it isn't there or isn't JSON
//! (packages/runtime/src/connections/codeHosts/changeSnapshot.ts, `parse` to `number`), and a part of it as one of the
//! contract's types.

use althar_rt_store::ReadError;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// `parse`: null where it isn't JSON.
pub fn parse(json: &str) -> Value {
    serde_json::from_str(json).unwrap_or(Value::Null)
}

/// `text(value, key)`: empty where there is no such text.
pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    text_or_none(value, key).unwrap_or("")
}

/// A key's text, where it is one.
pub fn text_or_none<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// `text(value, key) || null`.
pub fn text_or_null(value: &Value, key: &str) -> Option<String> {
    text_or_none(value, key)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
}

/// Whether a key's value is `true` itself.
pub fn is_true(value: &Value, key: &str) -> bool {
    value.get(key) == Some(&Value::Bool(true))
}

/// What a read made as one of the contract's types, said by `what` where the record held something else.
pub fn made<T: DeserializeOwned>(
    what: impl FnOnce() -> String,
    value: Value,
) -> Result<T, ReadError> {
    serde_json::from_value(value).map_err(|error| ReadError::unreadable(what(), error))
}

/// A value as one of the contract's types (`Schema.decodeUnknownOption`), or none where it isn't one. What the type
/// doesn't know of it is kept, where the TypeScript drops it: only a record a newer build wrote has any.
pub fn decoded<T: DeserializeOwned + Serialize>(value: Option<&Value>) -> Option<T> {
    let value = value?;
    let read: T = serde_json::from_value(value.clone()).ok()?;
    says_its_nulls(&serde_json::to_value(&read).ok()?, value).then_some(read)
}

/// Whether each null a value was read with is there in it. A generated type reads a key that isn't there as null, which
/// the contract's schema refuses where the key must be there; and it writes such a null out, where it leaves out one that
/// may be left out.
fn says_its_nulls(read: &Value, value: &Value) -> bool {
    match (read, value) {
        (Value::Object(read), Value::Object(value)) => read.iter().all(|(key, one)| {
            value
                .get(key)
                .map_or(!one.is_null(), |kept| says_its_nulls(one, kept))
        }),
        (Value::Array(read), Value::Array(value)) => {
            let same = read.len() == value.len();
            !same || (read.iter().zip(value)).all(|(one, kept)| says_its_nulls(one, kept))
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use althar_wire::generated::{BoardTask, GoneObject, PushRequestItemContent};
    use serde_json::json;

    use super::*;

    #[test]
    fn a_key_that_must_be_there_is_missed() {
        let mut asked = json!({ "url": "u", "where": "w", "product": "github", "head": "h", "commits": [], "count": 1,
            "moved": false, "blocked": null, "state": "open", "settledAt": null });
        assert!(decoded::<PushRequestItemContent>(Some(&asked)).is_some());
        asked.as_object_mut().unwrap().remove("blocked");
        assert!(decoded::<PushRequestItemContent>(Some(&asked)).is_none());
        assert!(decoded::<GoneObject>(Some(&json!({ "kind": "gone" }))).is_none());
        assert!(decoded::<Vec<BoardTask>>(Some(&json!([]))).is_some());
        assert!(decoded::<Vec<BoardTask>>(None).is_none());
    }
}
