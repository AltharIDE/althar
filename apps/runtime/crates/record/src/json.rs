//! JSON as the TypeScript runtime writes it, byte for byte: what either runtime wrote is read, compared as text and
//! digested by the other (docs/plans/native/runtime.md, 1.5). [`Json`] keeps an object's fields in the order they are
//! given, as a JavaScript object does; [`Json::text`] is `JSON.stringify`, and [`Json::canonical`] the store's
//! `canonicalJson`, whose keys are sorted (packages/persistence-sqlite/src/writes/canonicalJson.ts).

use std::cmp::Ordering;

use ring::digest::{SHA256, digest};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

/// A JSON value whose objects keep the order of their fields.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, which JavaScript has one kind of.
    Number(f64),
    /// Text.
    Text(String),
    /// An array.
    List(Vec<Json>),
    /// An object, its fields in the order they were given.
    Fields(Vec<(String, Json)>),
}

/// An object of fields in the order given, each a name and what converts into [`Json`]. One given with `if`, as
/// `"onto" if onto`, is left out where it is none, as a field JavaScript has as `undefined` is.
#[macro_export]
macro_rules! fields {
    ($($name:literal $(if $maybe:expr)? $(=> $value:expr)?),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut fields: Vec<(String, $crate::json::Json)> = Vec::new();
        $(
            $(if let Some(value) = $maybe { fields.push(($name.to_owned(), $crate::json::Json::from(value))); })?
            $(fields.push(($name.to_owned(), $crate::json::Json::from($value)));)?
        )*
        $crate::json::Json::Fields(fields)
    }};
}

impl Json {
    /// `JSON.parse` of a text, each object's fields kept in the order they stand in it: written again, what wasn't
    /// changed is as it was.
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// An object's field; none for what isn't an object, or has none of that name.
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.fields()?
            .iter()
            .find_map(|(field, value)| (field == name).then_some(value))
    }

    /// A text field of an object.
    pub fn text_of(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(Json::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// The fields of an object, in order.
    pub fn fields(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Fields(fields) => Some(fields),
            _ => None,
        }
    }

    /// An object's field, to be changed where it stands.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Json> {
        match self {
            Json::Fields(fields) => fields
                .iter_mut()
                .find_map(|(field, value)| (field == name).then_some(value)),
            _ => None,
        }
    }

    /// Sets an object's field where it stands; one it hasn't goes before the first of `before` that it has, or last.
    pub fn set_before(&mut self, name: &str, value: impl Into<Json>, before: &[&str]) {
        let value = value.into();
        if let Some(there) = self.get_mut(name) {
            *there = value;
            return;
        }
        if let Json::Fields(fields) = self {
            let at = fields
                .iter()
                .position(|(field, _)| before.contains(&field.as_str()));
            fields.insert(at.unwrap_or(fields.len()), (name.to_owned(), value));
        }
    }

    /// Takes a field out of an object: what it was.
    pub fn remove(&mut self, name: &str) -> Option<Json> {
        let Json::Fields(fields) = self else {
            return None;
        };
        let at = fields.iter().position(|(field, _)| field == name)?;
        Some(fields.remove(at).1)
    }

    /// `JSON.stringify` of it.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, false);
        out
    }

    /// `canonicalJson` of it: each object's keys sorted, so equal values always make equal text.
    pub fn canonical(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, true);
        out
    }

    /// `JSON.stringify(value, null, 2)` of it: a field or an item to a line, two spaces in at each depth.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write_pretty(&mut out, "\n");
        out
    }

    /// `line` is what starts one at the depth it is written at: a line break and its spaces.
    fn write_pretty(&self, out: &mut String, line: &str) {
        let inner = format!("{line}  ");
        match self {
            Json::List(items) if !items.is_empty() => {
                out.push('[');
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    out.push_str(&inner);
                    item.write_pretty(out, &inner);
                }
                out.push_str(line);
                out.push(']');
            }
            Json::Fields(fields) if !fields.is_empty() => {
                out.push('{');
                for (at, (name, value)) in in_order(fields, false).into_iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    out.push_str(&inner);
                    write_text(out, name);
                    out.push_str(": ");
                    value.write_pretty(out, &inner);
                }
                out.push_str(line);
                out.push('}');
            }
            other => other.write(out, false),
        }
    }

    fn write(&self, out: &mut String, sorted: bool) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Number(number) => out.push_str(&number_text(*number)),
            Json::Text(text) => write_text(out, text),
            Json::List(items) => {
                out.push('[');
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    item.write(out, sorted);
                }
                out.push(']');
            }
            Json::Fields(fields) => {
                out.push('{');
                for (at, (name, value)) in in_order(fields, sorted).into_iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    write_text(out, name);
                    out.push(':');
                    value.write(out, sorted);
                }
                out.push('}');
            }
        }
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Reading)
    }
}

struct Reading;

impl<'de> Visitor<'de> for Reading {
    type Value = Json;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("JSON")
    }

    fn visit_unit<E>(self) -> Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_bool<E>(self, flag: bool) -> Result<Json, E> {
        Ok(Json::Bool(flag))
    }

    fn visit_i64<E>(self, number: i64) -> Result<Json, E> {
        Ok(Json::Number(number as f64))
    }

    fn visit_u64<E>(self, number: u64) -> Result<Json, E> {
        Ok(Json::Number(number as f64))
    }

    fn visit_f64<E>(self, number: f64) -> Result<Json, E> {
        Ok(Json::Number(number))
    }

    fn visit_str<E>(self, text: &str) -> Result<Json, E> {
        Ok(Json::Text(text.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Json, A::Error> {
        let mut list = Vec::new();
        while let Some(item) = items.next_element()? {
            list.push(item);
        }
        Ok(Json::List(list))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Json, A::Error> {
        let mut object = Json::Fields(Vec::new());
        while let Some((name, value)) = entries.next_entry::<String, Json>()? {
            // Said twice, a field has its last value where it first stood, as `JSON.parse` has it.
            object.set_before(&name, value, &[]);
        }
        Ok(object)
    }
}

/// An object's fields as JavaScript gives them: those named as an array's places are first, by number, then the rest in
/// the order they were given, or sorted by their UTF-16 units, as `<` compares two texts.
fn in_order(fields: &[(String, Json)], sorted: bool) -> Vec<&(String, Json)> {
    let mut ordered: Vec<&(String, Json)> = fields.iter().collect();
    ordered.sort_by(|(a, _), (b, _)| match (place(a), place(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) if sorted => a.encode_utf16().cmp(b.encode_utf16()),
        (None, None) => Ordering::Equal,
    });
    ordered
}

/// The array place a key names, written as JavaScript writes one: `0`, `17`, never `017`, at most 2^32 - 2.
fn place(key: &str) -> Option<u32> {
    let whole = key == "0" || !key.starts_with('0');
    let digits = !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit());
    (whole && digits)
        .then(|| key.parse().ok())
        .flatten()
        .filter(|place| *place != u32::MAX)
}

/// A number as JavaScript writes it; one JSON can't say is `null`.
fn number_text(number: f64) -> String {
    if !number.is_finite() {
        return "null".to_owned();
    }
    ryu_js::Buffer::new().format_finite(number).to_owned()
}

/// A text as JSON, escaped as `JSON.stringify` escapes it: the quote, the backslash and what comes before a space.
fn write_text(out: &mut String, text: &str) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if control < ' ' => {
                out.push_str("\\u00");
                for digit in [u32::from(control) >> 4, u32::from(control) & 0xF] {
                    out.push(char::from_digit(digit, 16).unwrap_or('0'));
                }
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

/// SHA-256 of a text, as 64 lowercase hex digits (`sha256Hex`).
pub fn sha256_hex(text: &str) -> String {
    sha256_hex_of(text.as_bytes())
}

/// SHA-256 of bytes, as 64 lowercase hex digits.
pub fn sha256_hex_of(bytes: &[u8]) -> String {
    let digest = digest(&SHA256, bytes);
    let digit = |nibble: u8| char::from_digit(u32::from(nibble), 16).unwrap_or('0');
    (digest.as_ref().iter())
        .flat_map(|byte| [digit(byte >> 4), digit(byte & 0xF)])
        .collect()
}

/// A digest of the environment a child is started with, for its process record: which variables, and their values, so a
/// process either runtime started is known by the other (`environmentDigest`, packages/provider-adapters).
pub fn environment_digest<'a>(variables: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut variables: Vec<(&str, &str)> = variables.into_iter().collect();
    variables.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
    let entries = (variables.into_iter())
        .map(|(name, value)| Json::List(vec![name.into(), value.into()]))
        .collect();
    sha256_hex(&Json::List(entries).text())
}

/// An object read by serde_json has its keys sorted, not as they came: [`Json::canonical`] of it is what it was, and
/// [`Json::text`] only where nobody compares the order.
impl From<Value> for Json {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Json::Null,
            Value::Bool(flag) => Json::Bool(flag),
            Value::Number(number) => Json::Number(number.as_f64().unwrap_or(f64::NAN)),
            Value::String(text) => Json::Text(text),
            Value::Array(items) => Json::List(items.into_iter().map(Json::from).collect()),
            Value::Object(fields) => Json::Fields(
                (fields.into_iter())
                    .map(|(name, value)| (name, Json::from(value)))
                    .collect(),
            ),
        }
    }
}

impl From<bool> for Json {
    fn from(flag: bool) -> Self {
        Json::Bool(flag)
    }
}

impl From<f64> for Json {
    fn from(number: f64) -> Self {
        Json::Number(number)
    }
}

impl From<i64> for Json {
    fn from(number: i64) -> Self {
        Json::Number(number as f64)
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Self {
        Json::Text(text.to_owned())
    }
}

impl From<String> for Json {
    fn from(text: String) -> Self {
        Json::Text(text)
    }
}

impl From<&String> for Json {
    fn from(text: &String) -> Self {
        Json::Text(text.clone())
    }
}

impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(items: Vec<T>) -> Self {
        Json::List(items.into_iter().map(Into::into).collect())
    }
}

/// None is `null`; a field that is to be left out where it is none is given with `if` (`fields!`).
impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(maybe: Option<T>) -> Self {
        maybe.map_or(Json::Null, Into::into)
    }
}
