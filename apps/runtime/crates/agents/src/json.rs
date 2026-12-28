//! JSON as JavaScript reads and writes it, which is how agents and the runtime's record have it: an object's fields in
//! the order they came, those named by a whole number first; every number a double; and half of a character's two, which
//! an adapter that cuts its text by JavaScript's units may send alone, read as the replacement character.

use std::fmt::Write as _;

use serde::de::Error as _;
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

/// `JSON.stringify(value, null, 2)`.
pub fn stringify_spaced(value: &Value) -> String {
    fn write(out: &mut String, value: &Value, deep: usize) {
        let line = |out: &mut String, deep: usize| {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", deep));
        };
        match value {
            Value::Array(all) if !all.is_empty() => {
                out.push('[');
                for (at, one) in all.iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    line(out, deep + 1);
                    write(out, one, deep + 1);
                }
                line(out, deep);
                out.push(']');
            }
            Value::Object(fields) if !fields.is_empty() => {
                out.push('{');
                for (at, (key, one)) in entries(fields).into_iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    line(out, deep + 1);
                    write_text(out, key);
                    out.push_str(": ");
                    write(out, one, deep + 1);
                }
                line(out, deep);
                out.push('}');
            }
            plain => write_value(out, plain),
        }
    }
    let mut out = String::new();
    write(&mut out, value, 0);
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
/// one whichever way an agent's language writes it.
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

/// A text field that says something once trimmed, trimmed.
pub(crate) fn words(value: Option<&Value>) -> Option<&str> {
    let text = althar_kit::js::trim(value?.as_str()?);
    (!text.is_empty()).then_some(text)
}

/// A text field that isn't empty.
pub(crate) fn filled(value: Option<&Value>) -> Option<&str> {
    value?.as_str().filter(|text| !text.is_empty())
}

/// An object's fields: none for a list, a text or nothing.
pub fn fields(value: Option<&Value>) -> Option<&Fields> {
    value.and_then(Value::as_object)
}

/// The text of a field.
pub fn text<'a>(fields: Option<&'a Fields>, name: &str) -> Option<&'a str> {
    fields?.get(name)?.as_str()
}

/// `{ ...under, ...over }`.
pub fn over(mut under: Fields, over: Fields) -> Fields {
    for (name, value) in over {
        under.insert(name, value);
    }
    under
}

/// A number JavaScript worked out, as JSON writes it: a whole one with no point.
pub(crate) fn number_value(double: f64) -> Value {
    let mut value = Number::from_f64(double).map_or(Value::Null, Value::Number);
    whole(&mut value);
    value
}

/// `Number(text)`, of a text with something in it, where that is a finite number.
pub(crate) fn number_in(text: &str) -> Option<f64> {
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

/// A share or a sum given as a number, or as a number in a text.
pub(crate) fn number_of(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => number_in(text),
        _ => None,
    }
}

/// An object of texts, in JavaScript's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texts(Vec<(String, String)>);

impl Texts {
    /// Each with its value.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// The value of a name.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.iter()
            .find_map(|(one, value)| (one == name).then_some(value))
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Sets a name's value: in its place where it is there, last where it isn't.
    pub fn set(&mut self, name: &str, value: String) {
        match self.0.iter_mut().find(|(one, _)| one == name) {
            Some(there) => there.1 = value,
            None => self.0.push((name.to_owned(), value)),
        }
    }
}

impl<N: Into<String>, V: Into<String>> FromIterator<(N, V)> for Texts {
    fn from_iter<I: IntoIterator<Item = (N, V)>>(texts: I) -> Self {
        let texts = texts.into_iter();
        Self(
            texts
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
        )
    }
}

impl<'de> Deserialize<'de> for Texts {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let fields = Fields::deserialize(from)?;
        let texts = entries(&fields)
            .into_iter()
            .map(|(name, value)| match value {
                Value::String(text) => Ok((name.to_owned(), text.clone())),
                _ => Err(D::Error::custom("a value that isn't a text")),
            });
        texts.collect::<Result<_, _>>().map(Self)
    }
}

impl Serialize for Texts {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(self.iter())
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
        assert_eq!(
            stringify_spaced(&parse(r#"{"a":[],"b":[1,{}]}"#).expect("JSON")),
            "{\n  \"a\": [],\n  \"b\": [\n    1,\n    {}\n  ]\n}"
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
