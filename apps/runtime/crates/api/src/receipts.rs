//! How a command's receipt keeps what it answered, byte for byte the TypeScript's (`encodeWire`, packages/contracts/src/
//! protocol/wire.ts): a value whose arrays, objects and `undefined` say what they are, so a receipt either runtime kept
//! answers a retry made to the other.

use althar_record::fields;
use althar_record::json::Json;
use serde_json::{Map, Value};

use crate::commands::Gives;

/// How deep a value goes, at most.
const MAX_DEPTH: usize = 64;

/// What a command answered, as its receipt keeps it.
pub fn encoded(answer: &Value, gives: Gives) -> String {
    let data = match gives {
        Gives::Plain if answer.is_null() => typed("undefined", Json::Null),
        Gives::Plain => value(answer, &[]),
        Gives::Fields(order) => value(answer, order),
    };
    fields! { "version" => 1_i64, "data" => data }.text()
}

fn typed(kind: &str, value: Json) -> Json {
    fields! { "type" => kind, "value" => value }
}

fn value(said: &Value, order: &[&str]) -> Json {
    match said {
        Value::Array(items) => typed(
            "array",
            Json::List(items.iter().map(|item| value(item, order)).collect()),
        ),
        Value::Object(fields) => {
            // Its fields in the order given, and those of what is in it, then any it doesn't name, as they are read.
            let named = order.iter().filter_map(|name| fields.get_key_value(*name));
            let others = (fields.iter()).filter(|(name, _)| !order.contains(&name.as_str()));
            let entries = named
                .chain(others)
                .map(|(name, one)| Json::List(vec![name.into(), value(one, order)]));
            typed("object", Json::List(entries.collect()))
        }
        plain => plain.clone().into(),
    }
}

/// What a receipt says its command answered, as the call's JSON has it; none where it doesn't read.
pub fn decoded(text: &str) -> Option<Value> {
    let mut kept: Value = serde_json::from_str(text).ok()?;
    if kept["version"] != 1 {
        return None;
    }
    read(kept.get_mut("data")?.take(), 0)
}

fn read(kept: Value, depth: usize) -> Option<Value> {
    if depth > MAX_DEPTH {
        return None;
    }
    let Value::Object(mut typed) = kept else {
        return (!kept.is_array()).then_some(kept);
    };
    let value = typed.remove("value")?;
    match (typed.get("type")?.as_str()?, value) {
        ("undefined", Value::Null) => Some(Value::Null),
        // Text, as the contract's JSON says bytes and a large number.
        ("bigint" | "bytes", Value::String(text)) => Some(Value::String(text)),
        ("array", Value::Array(items)) => (items.into_iter())
            .map(|item| read(item, depth + 1))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        ("object", Value::Array(entries)) => {
            let mut fields = Map::new();
            for entry in entries {
                let Value::Array(entry) = entry else {
                    return None;
                };
                let [Value::String(name), value] = <[Value; 2]>::try_from(entry).ok()? else {
                    return None;
                };
                // A field that is `undefined` is left out, as the call's own JSON leaves it.
                if value["type"] == "undefined" {
                    continue;
                }
                if fields.insert(name, read(value, depth + 1)?).is_some() {
                    return None;
                }
            }
            Some(Value::Object(fields))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn keeps_what_the_typescript_keeps() {
        assert_eq!(
            encoded(&Value::Null, Gives::Plain),
            r#"{"version":1,"data":{"type":"undefined","value":null}}"#
        );
        assert_eq!(
            encoded(&json!(true), Gives::Plain),
            r#"{"version":1,"data":true}"#
        );
        let answer = json!({ "a": [1, null], "id": "x", "other": { "on": true } });
        let kept = encoded(&answer, Gives::Fields(&["id", "a", "absent"]));
        assert_eq!(
            kept,
            r#"{"version":1,"data":{"type":"object","value":[["id","x"],["a",{"type":"array","value":[1,null]}],["other",{"type":"object","value":[["on",true]]}]]}}"#
        );
        assert_eq!(decoded(&kept), Some(answer));
        assert_eq!(decoded(r#"{"version":2,"data":null}"#), None);
        assert_eq!(decoded(r#"{"version":1,"data":[1]}"#), None);
    }
}
