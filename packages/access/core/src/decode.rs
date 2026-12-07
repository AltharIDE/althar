//! Reading what arrives as JSON, field by field, the way the access list's schemas read it in TypeScript: every field
//! there, nulls only where a field may be null, strings measured as JavaScript measures them, numbers that are whole,
//! and fields no schema names left behind. Each refusal says where it was.

use serde_json::{Map, Value};

use crate::js;

/// What was wrong, and where: `people[2].teams[0].team: not a team id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Malformed(pub String);

impl std::fmt::Display for Malformed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Malformed {}

pub type Decoded<T> = Result<T, Malformed>;

pub fn malformed<T>(at: &str, what: &str) -> Decoded<T> {
    Err(Malformed(if at.is_empty() {
        what.to_owned()
    } else {
        format!("{at}: {what}")
    }))
}

pub fn inner(at: &str, key: &str) -> String {
    if at.is_empty() {
        key.to_owned()
    } else {
        format!("{at}.{key}")
    }
}

pub fn object<'v>(value: &'v Value, at: &str) -> Decoded<&'v Map<String, Value>> {
    match value {
        Value::Object(map) => Ok(map),
        _ => malformed(at, "not an object"),
    }
}

/// A field that must be there, whatever it holds.
pub fn field<'v>(map: &'v Map<String, Value>, key: &str, at: &str) -> Decoded<&'v Value> {
    map.get(key)
        .map_or_else(|| malformed(&inner(at, key), "missing"), Ok)
}

/// A field that may be left out.
pub fn optional<'v>(map: &'v Map<String, Value>, key: &str) -> Option<&'v Value> {
    map.get(key)
}

pub fn string(value: &Value, at: &str) -> Decoded<String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        _ => malformed(at, "not a string"),
    }
}

/// A string of `min..=max` UTF-16 units, as JavaScript counts its length.
pub fn bounded(value: &Value, at: &str, min: usize, max: usize) -> Decoded<String> {
    let text = string(value, at)?;
    let length = js::len(&text);
    if length < min || length > max {
        return malformed(at, &format!("not {min} to {max} characters long"));
    }
    Ok(text)
}

/// A string of characters `allowed` alone, `min..=max` of them.
pub fn made_of(
    value: &Value,
    at: &str,
    min: usize,
    max: usize,
    allowed: fn(u8) -> bool,
) -> Decoded<String> {
    let text = string(value, at)?;
    if text.len() < min || text.len() > max || !text.bytes().all(allowed) {
        return malformed(at, "not in the form it takes");
    }
    Ok(text)
}

/// An id of a kind: its prefix, an underscore and 32 lowercase hex digits, as every client already names things.
pub fn id(value: &Value, at: &str, prefix: &str) -> Decoded<String> {
    let text = string(value, at)?;
    if !is_id(&text, prefix) {
        return malformed(at, &format!("not a {prefix} id"));
    }
    Ok(text)
}

pub fn is_id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('_'))
        .is_some_and(|hex| {
            hex.len() == 32
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

pub fn boolean(value: &Value, at: &str) -> Decoded<bool> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        _ => malformed(at, "not true or false"),
    }
}

/// Any number: JavaScript has one kind, so `1` and `1.0` are the same.
pub fn number(value: &Value, at: &str) -> Decoded<f64> {
    match value.as_f64() {
        Some(n) if value.is_number() => Ok(n),
        _ => malformed(at, "not a number"),
    }
}

/// The largest whole number JavaScript holds exactly.
pub const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// A whole number JavaScript holds exactly (`Number.isSafeInteger`), at least `min`.
pub fn whole(value: &Value, at: &str, min: i64) -> Decoded<i64> {
    let n = number(value, at)?;
    if n.fract() != 0.0 || n.abs() > MAX_SAFE {
        return malformed(at, "not a whole number");
    }
    // Exact: n is whole and within 2^53.
    let whole = n as i64;
    if whole < min {
        return malformed(at, &format!("less than {min}"));
    }
    Ok(whole)
}

/// One of a fixed set of names.
pub fn one_of<T: Copy>(value: &Value, at: &str, choices: &[(&str, T)]) -> Decoded<T> {
    let text = string(value, at)?;
    choices.iter().find(|(name, _)| *name == text).map_or_else(
        || malformed(at, "not one it knows"),
        |(_, choice)| Ok(*choice),
    )
}

/// A value that may be null, but is there.
pub fn nullable<T>(
    value: &Value,
    at: &str,
    read: impl FnOnce(&Value, &str) -> Decoded<T>,
) -> Decoded<Option<T>> {
    if value.is_null() {
        Ok(None)
    } else {
        read(value, at).map(Some)
    }
}

pub fn array<T>(
    value: &Value,
    at: &str,
    mut read: impl FnMut(&Value, &str) -> Decoded<T>,
) -> Decoded<Vec<T>> {
    match value {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| read(item, &format!("{at}[{i}]")))
            .collect(),
        _ => malformed(at, "not a list"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_numbers_as_javascript_has_them() {
        assert_eq!(whole(&json!(7), "n", 1), Ok(7));
        assert_eq!(whole(&json!(7.0), "n", 1), Ok(7));
        assert!(whole(&json!(7.5), "n", 1).is_err());
        assert!(whole(&json!(0), "n", 1).is_err());
        assert!(whole(&json!(9_007_199_254_740_992u64), "n", 1).is_err());
        assert!(whole(&json!("7"), "n", 1).is_err());
        assert_eq!(
            whole(&json!(9_007_199_254_740_991u64), "n", 1),
            Ok(9_007_199_254_740_991)
        );
    }

    #[test]
    fn says_where_it_went_wrong() {
        let value = json!({ "teams": [{ "id": "team_0" }] });
        let map = object(&value, "").unwrap();
        let teams = field(map, "teams", "").unwrap();
        let error = array(teams, "teams", |team, at| {
            id(
                field(object(team, at)?, "id", at)?,
                &inner(at, "id"),
                "team",
            )
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "teams[0].id: not a team id");
        assert_eq!(field(map, "people", "").unwrap_err().0, "people: missing");
        assert_eq!(
            string(&json!(7), "teams[0].name").unwrap_err().0,
            "teams[0].name: not a string"
        );
    }

    #[test]
    fn measures_strings_in_utf16_units() {
        assert!(bounded(&json!("😀".repeat(100)), "name", 1, 200).is_ok());
        assert!(bounded(&json!("😀".repeat(101)), "name", 1, 200).is_err());
        assert!(bounded(&json!(""), "name", 1, 200).is_err());
    }
}
