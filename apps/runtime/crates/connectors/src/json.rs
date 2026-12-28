//! JSON as JavaScript reads and writes it, which is how services and the runtime's record have it: an object's fields in
//! the order they came, those named by a whole number first; every number a double; and half of a character's two, which
//! a service that cuts its text by JavaScript's units may send alone, read as the replacement character.

use std::fmt::Write as _;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Number, Value};

/// An object's fields.
pub type Fields = Map<String, Value>;

/// The place in a list a name is, as JavaScript reads one: a whole number below 2^32 - 1, written plainly.
fn place(key: &str) -> Option<u32> {
    let plain = key == "0" || (!key.starts_with('0') && key.bytes().all(|b| b.is_ascii_digit()));
    key.parse::<u32>()
        .ok()
        .filter(|at| plain && *at != u32::MAX)
}

/// `Object.entries(fields)`: those named by a place in a list first, by number, then the rest as they came.
pub fn entries(fields: &Fields) -> Vec<(&str, &Value)> {
    let mut places: Vec<(u32, &str, &Value)> = Vec::new();
    let mut names = Vec::new();
    for (key, value) in fields {
        match place(key) {
            Some(at) => places.push((at, key, value)),
            None => names.push((key.as_str(), value)),
        }
    }
    places.sort_unstable_by_key(|(at, ..)| *at);
    let places = places.into_iter().map(|(_, key, value)| (key, value));
    places.chain(names).collect()
}

/// A number as JavaScript writes it.
pub fn number(number: &Number) -> String {
    /// Every whole number up to here is a double of its own.
    const EXACT: i64 = 1 << 53;
    match number.as_i64() {
        Some(whole) if (-EXACT..=EXACT).contains(&whole) => whole.to_string(),
        _ => {
            let double = number.as_f64().unwrap_or_default();
            ryu_js::Buffer::new().format(double).to_owned()
        }
    }
}

fn write_text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c < ' ' => {
                // Writing to a text can't fail.
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(said) => out.push_str(if *said { "true" } else { "false" }),
        Value::Number(one) => out.push_str(&number(one)),
        Value::String(text) => write_text(out, text),
        Value::Array(all) => {
            out.push('[');
            for (at, one) in all.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write_value(out, one);
            }
            out.push(']');
        }
        Value::Object(fields) => {
            out.push('{');
            for (at, (key, one)) in entries(fields).into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write_text(out, key);
                out.push(':');
                write_value(out, one);
            }
            out.push('}');
        }
    }
}

/// `JSON.stringify(value)`.
pub fn stringify(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

/// The four hexadecimal digits of an escape (`\uXXXX`) that starts at `at`, as a number.
fn escaped(text: &[u8], at: usize) -> Option<u16> {
    if text.get(at..at + 2)? != b"\\u" {
        return None;
    }
    let digits = std::str::from_utf8(text.get(at + 2..at + 6)?).ok()?;
    u16::from_str_radix(digits, 16).ok()
}

/// JSON's text with each escape that is half a character alone made the replacement character's.
fn mended(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut from, mut at) = (0, 0);
    while let Some(byte) = bytes.get(at) {
        if *byte != b'\\' {
            at += 1;
            continue;
        }
        let Some(unit) = escaped(bytes, at) else {
            at += 2;
            continue;
        };
        let whole = (0xD800..0xDC00).contains(&unit)
            && escaped(bytes, at + 6).is_some_and(|next| (0xDC00..0xE000).contains(&next));
        if whole {
            at += 12;
            continue;
        }
        if (0xD800..0xE000).contains(&unit) {
            out.push_str(text.get(from..at).unwrap_or_default());
            out.push_str("\\ufffd");
            from = at + 6;
        }
        at += 6;
    }
    out.push_str(text.get(from..).unwrap_or_default());
    out
}

/// Every whole number written as a fraction (`200000.0`, `2e5`) made the whole number JavaScript reads it as, so a count is
/// one whichever way a service writes it.
fn whole(value: &mut Value) {
    /// Every whole number up to here is a double of its own.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    match value {
        Value::Number(number) if number.is_f64() => {
            let double = number.as_f64().unwrap_or_default();
            if double.fract() == 0.0 && double.abs() <= EXACT {
                *number = Number::from(double as i64);
            }
        }
        Value::Array(all) => all.iter_mut().for_each(whole),
        Value::Object(fields) => fields.values_mut().for_each(whole),
        _ => {}
    }
}

/// `JSON.parse(text)`, or why it isn't JSON.
pub fn parse(text: &str) -> Result<Value, serde_json::Error> {
    let read = serde_json::from_str(text).or_else(|error| {
        if text.contains("\\u") {
            serde_json::from_str(&mended(text))
        } else {
            Err(error)
        }
    });
    read.map(|mut value| {
        whole(&mut value);
        value
    })
}

/// An object of the fields given, in their order: one that is none is left out of it.
pub fn fields<const N: usize>(given: [(&str, Option<Value>); N]) -> Value {
    let given = given
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)));
    Value::Object(given.collect())
}

/// A number as JavaScript has every one: a double, written with no point where it is whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Num(pub f64);

impl Num {
    /// It as JSON has it.
    pub fn value(self) -> Value {
        let mut value = Number::from_f64(self.0).map_or(Value::Null, Value::Number);
        whole(&mut value);
        value
    }

    /// Whether it is a whole number: `Number.isInteger(n)`.
    pub fn is_whole(self) -> bool {
        self.0.is_finite() && self.0.fract() == 0.0
    }
}

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(ryu_js::Buffer::new().format(self.0))
    }
}

impl From<u32> for Num {
    fn from(whole: u32) -> Self {
        Self(f64::from(whole))
    }
}

impl From<usize> for Num {
    fn from(count: usize) -> Self {
        // A count held in memory is far below what a double holds exactly.
        Self(count as f64)
    }
}

impl Serialize for Num {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        self.value().serialize(to)
    }
}

impl<'de> Deserialize<'de> for Num {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        f64::deserialize(from).map(Self)
    }
}

/// `Number(id)`, as JSON has it: null for what is no number.
pub fn as_number(id: &str) -> Value {
    number_in(id).map_or(Value::Null, |id| Num(id).value())
}

/// `Number(text)`, of a text with something in it, where that is a finite number.
pub fn number_in(text: &str) -> Option<f64> {
    let text = althar_kit::js::trim(text);
    let digits = |prefix: [&str; 2], radix| {
        let digits = text
            .strip_prefix(prefix[0])
            .or_else(|| text.strip_prefix(prefix[1]))?;
        let plain = digits.chars().all(|digit| digit.is_digit(radix));
        (plain && !digits.is_empty()).then(|| {
            let add = |sum: f64, digit: char| {
                sum * f64::from(radix) + f64::from(digit.to_digit(radix).unwrap_or_default())
            };
            digits.chars().fold(0.0, add)
        })
    };
    // Rust reads `inf`, `nan` and `infinity` too, the first two of which are no number to JavaScript.
    let written = text
        .chars()
        .all(|c| matches!(c, '0'..='9' | '.' | '+' | '-' | 'e' | 'E'));
    digits(["0x", "0X"], 16)
        .or_else(|| digits(["0o", "0O"], 8))
        .or_else(|| digits(["0b", "0B"], 2))
        .or_else(|| written.then(|| text.parse().ok()).flatten())
        .filter(|double: &f64| double.is_finite())
}

/// A field that may be left out, and may be null where it isn't: `T | null | undefined`.
pub mod said {
    use super::{Deserialize, Deserializer, Serialize, Serializer};

    /// Null where the field is there and says so.
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Option::deserialize(from).map(Some)
    }

    /// The value, or null; a field left out is skipped before this is asked.
    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<Option<T>>,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_ref().and_then(Option::as_ref).serialize(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(text: &str) -> String {
        stringify(&parse(text).expect("JSON"))
    }

    #[test]
    fn writes_as_javascript_does() {
        assert_eq!(
            round(r#"{"b":1.0,"10":-0.0,"2":1e21,"a":[1.50,9007199254740993,"\u001f\u2028\/"]}"#),
            "{\"2\":1e+21,\"10\":0,\"b\":1,\"a\":[1.5,9007199254740992,\"\\u001f\u{2028}/\"]}"
        );
    }

    #[test]
    fn reads_half_a_character_as_the_replacement_character() {
        assert_eq!(round(r#""a\ud83d""#), "\"a\u{fffd}\"");
        assert_eq!(
            round(r#""\ude00b\ud83d\ude00\\ud83d""#),
            "\"\u{fffd}b😀\\\\ud83d\""
        );
        assert!(parse(r#""\ud83d"#).is_err());
        assert!(parse("\\").is_err());
    }
}
