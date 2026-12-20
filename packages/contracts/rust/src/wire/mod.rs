//! The wire's own JSON (packages/contracts/src/protocol/wire.ts), as each frame's body carries it: `{"version":1,
//! "data":…}`, where an array or an object says it is one (`{"type":"array","value":[…]}`, `{"type":"object","value":
//! [[key, value], …]}`), and what JSON lacks says what it is too: `undefined`, a `bigint` as its digits, `bytes` as
//! base64. A value a person wrote can't pass for the protocol's, since no object goes bare.
//!
//! [`Wire`] is a value as the wire has it, losing nothing, for the round trips the tests make; the transport reads a
//! frame straight into plain JSON ([`decode_json`]), as the contract's JSON form is what its calls' types read.

mod finite;
pub(crate) mod values;

use std::cell::Cell;
use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeStruct};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Number, Value};

pub use finite::{NotFinite, check_finite};
pub use values::{Flag, Float, Lit, Never, tri};
#[doc(hidden)]
pub use values::{literal_index, tag_of};

/// The wire's version, which every frame says.
pub const WIRE_VERSION: u64 = 1;
/// How deep a value may be, counting each array and object, as wire.ts counts.
pub const MAX_DEPTH: usize = 64;
/// How many values one message may hold, every one counted, as wire.ts counts.
pub const MAX_VALUES: usize = 1_000_000;
/// The longest `bigint` the wire carries, in characters.
const MAX_BIGINT: usize = 128;

/// A value as the wire carries it, every kind it has kept apart, objects' fields in the order they came.
#[derive(Clone, Debug, PartialEq)]
pub enum Wire {
    Undefined,
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    BigInt(String),
    Bytes(Vec<u8>),
    Array(Vec<Wire>),
    Object(Vec<(String, Wire)>),
}

impl Wire {
    /// The value as the contract's JSON form has it: `undefined` is null, a `bigint` its digits, bytes their base64.
    pub fn into_json(self) -> Value {
        match self {
            Wire::Undefined | Wire::Null => Value::Null,
            Wire::Bool(flag) => Value::Bool(flag),
            Wire::Number(number) => Value::Number(number),
            Wire::String(text) | Wire::BigInt(text) => Value::String(text),
            Wire::Bytes(bytes) => Value::String(STANDARD.encode(bytes)),
            Wire::Array(items) => Value::Array(items.into_iter().map(Wire::into_json).collect()),
            Wire::Object(fields) => Value::Object(
                fields
                    .into_iter()
                    .map(|(key, part)| (key, part.into_json()))
                    .collect(),
            ),
        }
    }
}

impl From<Value> for Wire {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Wire::Null,
            Value::Bool(flag) => Wire::Bool(flag),
            Value::Number(number) => Wire::Number(number),
            Value::String(text) => Wire::String(text),
            Value::Array(items) => Wire::Array(items.into_iter().map(Wire::from).collect()),
            Value::Object(fields) => Wire::Object(
                fields
                    .into_iter()
                    .map(|(key, part)| (key, Wire::from(part)))
                    .collect(),
            ),
        }
    }
}

/// Why a frame's body isn't the wire's, said without its contents, as wire.ts keeps them out of its error.
#[derive(Debug)]
pub struct WireError(String);

impl fmt::Display for WireError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid or excessively complex Althar wire message: {}",
            self.0
        )
    }
}

impl std::error::Error for WireError {}

impl From<serde_json::Error> for WireError {
    fn from(error: serde_json::Error) -> Self {
        // serde_json's errors name a place, never the text, so they're safe to keep.
        WireError(error.to_string())
    }
}

/// Reads a frame's body, losing nothing but a lone surrogate (see [`mended`]).
pub fn decode(bytes: &[u8]) -> Result<Wire, WireError> {
    let bytes = mended(bytes);
    let mut reader = serde_json::Deserializer::from_slice(&bytes);
    // The depth is the wire's to bound, and it does as it reads (`MAX_DEPTH`); a tagged value is deeper JSON than the
    // value it holds, and serde_json's own bound would refuse what wire.ts takes. So nothing here may read a tree that
    // doesn't count its depth: a value is read by `Reading`, which does; anything else is read as text or a number, or
    // skipped (`IgnoredAny`, which serde_json does without recursing), never as a `Value`.
    reader.disable_recursion_limit();
    let count = Cell::new(0);
    let wire = Envelope { count: &count }.deserialize(&mut reader)?;
    reader.end()?;
    Ok(wire)
}

/// Reads a frame's body as the contract's JSON form, as a call's types read it.
pub fn decode_json(bytes: &[u8]) -> Result<Value, WireError> {
    decode(bytes).map(Wire::into_json)
}

/// JSON with each lone surrogate made U+FFFD. JSON.stringify writes half an emoji (a string cut through one, as `slice`
/// can) as an escape, `\ud83d`, which Rust's strings can't hold and serde_json refuses: one such character would lose
/// the whole message. It becomes the replacement character, as `String::from_utf16_lossy` makes it. Both escapes are six
/// bytes, so it's mended in place, and copied only where there's one to mend.
pub fn mended(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    let lone = lone_surrogates(bytes);
    if lone.is_empty() {
        return std::borrow::Cow::Borrowed(bytes);
    }
    let mut mended = bytes.to_vec();
    for at in lone {
        mended[at..at + 6].copy_from_slice(b"\\ufffd");
    }
    std::borrow::Cow::Owned(mended)
}

/// Where each `\uXXXX` escape of a surrogate without its other half starts. A backslash is only ever in a string in
/// JSON, so every one starts an escape.
fn lone_surrogates(bytes: &[u8]) -> Vec<usize> {
    let unit = |at: usize| -> Option<u16> {
        let digits = bytes.get(at..at + 6)?;
        if digits[0] != b'\\' || digits[1] != b'u' {
            return None;
        }
        u16::from_str_radix(std::str::from_utf8(&digits[2..]).ok()?, 16).ok()
    };
    let (high, low) = (0xD800..=0xDBFF, 0xDC00..=0xDFFF);
    let mut lone = Vec::new();
    let mut at = 0;
    while let Some(found) = bytes
        .get(at..)
        .and_then(|rest| rest.iter().position(|byte| *byte == b'\\'))
    {
        at += found;
        match unit(at) {
            Some(first) if high.contains(&first) => {
                if unit(at + 6).is_some_and(|second| low.contains(&second)) {
                    at += 12;
                } else {
                    lone.push(at);
                    at += 6;
                }
            }
            Some(first) if low.contains(&first) => {
                lone.push(at);
                at += 6;
            }
            Some(_) => at += 6,
            // Any other escape is two bytes: `\\` among them, so an escaped backslash is never read as one that starts.
            None => at += 2,
        }
    }
    lone
}

/// Writes a value as a frame's body.
pub fn encode(wire: &Wire) -> Result<Vec<u8>, WireError> {
    let count = Cell::new(0);
    let body = serde_json::to_vec(&Framed(&Tagged {
        value: wire,
        depth: 0,
        count: &count,
    }))?;
    Ok(body)
}

/// Writes plain JSON, as a call's payload is, as a frame's body: every array and object says it is one.
pub fn encode_json(value: &Value) -> Result<Vec<u8>, WireError> {
    let count = Cell::new(0);
    let body = serde_json::to_vec(&Framed(&Tagged {
        value,
        depth: 0,
        count: &count,
    }))?;
    Ok(body)
}

/// Counts a value, and refuses one too deep or one too many, as wire.ts does of each it meets.
fn counted(depth: usize, count: &Cell<usize>) -> Result<(), String> {
    count.set(count.get() + 1);
    if depth > MAX_DEPTH || count.get() > MAX_VALUES {
        return Err("too deep, or too many values".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------------
// Reading

struct Envelope<'a> {
    count: &'a Cell<usize>,
}

impl<'de> DeserializeSeed<'de> for Envelope<'_> {
    type Value = Wire;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Wire, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Envelope<'_> {
    type Value = Wire;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the wire's envelope, {\"version\":1,\"data\":…}")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Wire, A::Error> {
        let (mut version, mut data) = (None, None);
        while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
            match &*key {
                // Read as a number, never as a tree: the whole frame is read with serde_json's own depth limit off, so
                // a `version` built as a `Value` would recurse as deep as a hostile frame nests, past any stack.
                "version" if version.is_none() => version = Some(map.next_value::<f64>()?),
                "data" if data.is_none() => {
                    data = Some(map.next_value_seed(Reading {
                        depth: 0,
                        count: self.count,
                    })?)
                }
                "version" | "data" => return Err(de::Error::custom("a key said twice")),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        // As wire.ts checks it, `version === 1`: however the number is spelled.
        if version != Some(WIRE_VERSION as f64) {
            return Err(de::Error::custom("not the wire's version 1"));
        }
        data.ok_or_else(|| de::Error::custom("no data"))
    }
}

/// A value, `depth` deep.
#[derive(Clone, Copy)]
struct Reading<'a> {
    depth: usize,
    count: &'a Cell<usize>,
}

impl Reading<'_> {
    fn count<E: de::Error>(&self) -> Result<(), E> {
        counted(self.depth, self.count).map_err(E::custom)
    }
}

impl<'de> DeserializeSeed<'de> for Reading<'_> {
    type Value = Wire;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Wire, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Reading<'_> {
    type Value = Wire;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a value as the wire has it")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Wire, E> {
        self.count()?;
        Ok(Wire::Null)
    }

    fn visit_bool<E: de::Error>(self, flag: bool) -> Result<Wire, E> {
        self.count()?;
        Ok(Wire::Bool(flag))
    }

    fn visit_i64<E: de::Error>(self, number: i64) -> Result<Wire, E> {
        self.count()?;
        Ok(Wire::Number(number.into()))
    }

    fn visit_u64<E: de::Error>(self, number: u64) -> Result<Wire, E> {
        self.count()?;
        Ok(Wire::Number(number.into()))
    }

    fn visit_f64<E: de::Error>(self, number: f64) -> Result<Wire, E> {
        self.count()?;
        Number::from_f64(number)
            .map(Wire::Number)
            .ok_or_else(|| E::custom("a number that isn't finite"))
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Wire, E> {
        self.count()?;
        Ok(Wire::String(text.to_owned()))
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Wire, E> {
        self.count()?;
        Ok(Wire::String(text))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<Wire, A::Error> {
        Err(de::Error::custom(
            "a bare array: the wire says an array is one",
        ))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Wire, A::Error> {
        self.count()?;
        // `type` comes before `value`, as JSON.stringify writes the object wire.ts makes, so the value is read as what
        // it is as it comes, never held as JSON and read again.
        let mut kind: Option<String> = None;
        let mut value = None;
        while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
            match &*key {
                "type" if kind.is_none() && value.is_none() => kind = Some(map.next_value()?),
                "value" if value.is_none() => {
                    let Some(kind) = kind.as_deref() else {
                        return Err(de::Error::custom("a value before its type"));
                    };
                    value = Some(map.next_value_seed(Tag { kind, inner: self })?);
                }
                "type" | "value" => return Err(de::Error::custom("a key said twice")),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        value.ok_or_else(|| de::Error::custom("a tagged value without its value"))
    }
}

/// What a tagged value holds, read as its type says.
struct Tag<'a, 'b> {
    kind: &'a str,
    inner: Reading<'b>,
}

impl<'de> DeserializeSeed<'de> for Tag<'_, '_> {
    type Value = Wire;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Wire, D::Error> {
        let deeper = Reading {
            depth: self.inner.depth + 1,
            count: self.inner.count,
        };
        match self.kind {
            "undefined" => {
                // Null, and nothing else: an option of anything is `None` only for null.
                if Option::<IgnoredAny>::deserialize(deserializer)?.is_some() {
                    return Err(de::Error::custom("undefined holds null"));
                }
                Ok(Wire::Undefined)
            }
            "bigint" => {
                let digits = String::deserialize(deserializer)?;
                let body = digits.strip_prefix('-').unwrap_or(&digits);
                let canonical = body == "0" || (!body.is_empty() && !body.starts_with('0'));
                if digits.len() > MAX_BIGINT
                    || !canonical
                    || !body.bytes().all(|byte| byte.is_ascii_digit())
                {
                    return Err(de::Error::custom("a bigint that isn't one"));
                }
                Ok(Wire::BigInt(digits))
            }
            "bytes" => {
                let text = String::deserialize(deserializer)?;
                let bytes = STANDARD
                    .decode(&text)
                    .map_err(|_| de::Error::custom("bytes that aren't base64"))?;
                // wire.ts takes only what it would write itself, so one value has one spelling.
                if STANDARD.encode(&bytes) != text {
                    return Err(de::Error::custom("bytes in another spelling of base64"));
                }
                Ok(Wire::Bytes(bytes))
            }
            "array" => deserializer.deserialize_seq(Items(deeper)),
            "object" => deserializer.deserialize_seq(Entries(deeper)),
            _ => Err(de::Error::custom("a type the wire doesn't have")),
        }
    }
}

struct Items<'a>(Reading<'a>);

impl<'de> Visitor<'de> for Items<'_> {
    type Value = Wire;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an array's items")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Wire, A::Error> {
        let mut read = Vec::with_capacity(items.size_hint().unwrap_or(0).min(4096));
        while let Some(item) = items.next_element_seed(self.0)? {
            read.push(item);
        }
        Ok(Wire::Array(read))
    }
}

struct Entries<'a>(Reading<'a>);

impl<'de> Visitor<'de> for Entries<'_> {
    type Value = Wire;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object's entries, each [key, value]")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<Wire, A::Error> {
        let mut read: Vec<(String, Wire)> =
            Vec::with_capacity(entries.size_hint().unwrap_or(0).min(4096));
        let mut keys = std::collections::HashSet::new();
        while let Some((key, value)) = entries.next_element_seed(Entry(self.0))? {
            if !keys.insert(key.clone()) {
                return Err(de::Error::custom("a key said twice"));
            }
            read.push((key, value));
        }
        Ok(Wire::Object(read))
    }
}

struct Entry<'a>(Reading<'a>);

impl<'de> DeserializeSeed<'de> for Entry<'_> {
    type Value = (String, Wire);

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Entry<'_> {
    type Value = (String, Wire);

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an entry, [key, value]")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut pair: A) -> Result<Self::Value, A::Error> {
        let key: String = pair
            .next_element()?
            .ok_or_else(|| de::Error::custom("an entry without its key"))?;
        let value = pair
            .next_element_seed(self.0)?
            .ok_or_else(|| de::Error::custom("an entry without its value"))?;
        if pair.next_element::<IgnoredAny>()?.is_some() {
            return Err(de::Error::custom("an entry of more than two"));
        }
        Ok((key, value))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Writing

/// `{"version":1,"data":…}`, in wire.ts's order.
struct Framed<'a, T>(&'a T);

impl<T: Serialize> Serialize for Framed<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut envelope = serializer.serialize_struct("Wire", 2)?;
        envelope.serialize_field("version", &WIRE_VERSION)?;
        envelope.serialize_field("data", self.0)?;
        envelope.end()
    }
}

/// A value written as the wire has it, `depth` deep.
struct Tagged<'a, T: ?Sized> {
    value: &'a T,
    depth: usize,
    count: &'a Cell<usize>,
}

/// `{"type":…,"value":…}`.
fn tagged<S: Serializer, V: Serialize + ?Sized>(
    serializer: S,
    kind: &str,
    value: &V,
) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(2))?;
    map.serialize_entry("type", kind)?;
    map.serialize_entry("value", value)?;
    map.end()
}

/// An array's items or an object's entries (`[key, value]`), each written as the wire has it, a level deeper.
struct Each<'a, T: ?Sized> {
    parts: &'a T,
    depth: usize,
    count: &'a Cell<usize>,
}

impl<'a, T: ?Sized> Tagged<'a, T> {
    fn each<U: ?Sized>(&self, parts: &'a U) -> Each<'a, U> {
        Each {
            parts,
            depth: self.depth + 1,
            count: self.count,
        }
    }
}

impl<'a, T: ?Sized> Each<'a, T> {
    fn one<U: ?Sized>(&self, value: &'a U) -> Tagged<'a, U> {
        Tagged {
            value,
            depth: self.depth,
            count: self.count,
        }
    }
}

impl Serialize for Tagged<'_, Wire> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        counted(self.depth, self.count).map_err(serde::ser::Error::custom)?;
        match self.value {
            Wire::Undefined => tagged(serializer, "undefined", &()),
            Wire::Null => serializer.serialize_unit(),
            Wire::Bool(flag) => serializer.serialize_bool(*flag),
            Wire::Number(number) => number.serialize(serializer),
            Wire::String(text) => serializer.serialize_str(text),
            Wire::BigInt(digits) => tagged(serializer, "bigint", digits),
            Wire::Bytes(bytes) => tagged(serializer, "bytes", &STANDARD.encode(bytes)),
            Wire::Array(items) => tagged(serializer, "array", &self.each(items.as_slice())),
            Wire::Object(fields) => tagged(serializer, "object", &self.each(fields.as_slice())),
        }
    }
}

impl Serialize for Tagged<'_, Value> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        counted(self.depth, self.count).map_err(serde::ser::Error::custom)?;
        match self.value {
            Value::Array(items) => tagged(serializer, "array", &self.each(items.as_slice())),
            Value::Object(fields) => tagged(serializer, "object", &self.each(fields)),
            plain => plain.serialize(serializer),
        }
    }
}

impl Serialize for Each<'_, [Wire]> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.parts.iter().map(|item| self.one(item)))
    }
}

impl Serialize for Each<'_, [Value]> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.parts.iter().map(|item| self.one(item)))
    }
}

impl Serialize for Each<'_, [(String, Wire)]> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.parts.iter().map(|(key, value)| (key, self.one(value))))
    }
}

impl Serialize for Each<'_, serde_json::Map<String, Value>> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.parts.iter().map(|(key, value)| (key, self.one(value))))
    }
}
