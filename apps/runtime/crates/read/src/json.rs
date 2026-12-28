//! What the store keeps as JSON (snapshots, payloads): what it holds, or nothing where it isn't there or isn't JSON
//! (packages/runtime/src/connections/codeHosts/changeSnapshot.ts, `parse` to `number`), and a part of it as one of the
//! contract's types.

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

/// A value as one of the contract's types (`Schema.decodeUnknownOption`), or none where it isn't one. What the type
/// doesn't know of it is kept, where the TypeScript drops it: only a record a newer build wrote has any.
pub fn decoded<T: DeserializeOwned>(value: Option<&Value>) -> Option<T> {
    serde_json::from_value(value?.clone()).ok()
}
