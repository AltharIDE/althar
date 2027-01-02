//! The profile's desktop.json, as Electron's main keeps it (apps/desktop/src/main/preferences/preferences.ts): the app's
//! icon, where Althar shows while the person works in another app, this install's id and the app's own preferences,
//! each a key of its own. Writing one keeps the rest, one write at a time, and whole: a new file takes the old one's
//! place, so a write cut short never leaves half of one.
//!
//! Both apps read and write the same file, so it is written as Electron's main writes it, `JSON.stringify(kept, null,
//! 2)` and a newline, with every key where it was: an object here keeps its order (`Json`), which `serde_json`'s map,
//! sorted by key, would not.
//!
//! Each read and write is the disk's: the app makes them off the window's thread.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use althar_client::kept;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

/// A JSON value with each object's keys in the order they came, as JavaScript keeps them.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// A value to keep, from serde's: an object's keys in the order serde's map has them.
    pub fn of(value: &Value) -> Json {
        match value {
            Value::Null => Json::Null,
            Value::Bool(on) => Json::Bool(*on),
            Value::Number(number) => Json::Number(number.clone()),
            Value::String(text) => Json::String(text.clone()),
            Value::Array(items) => Json::Array(items.iter().map(Json::of).collect()),
            Value::Object(map) => Json::Object(
                map.iter()
                    .map(|(key, value)| (key.clone(), Json::of(value)))
                    .collect(),
            ),
        }
    }

    /// The same value as serde reads one.
    pub fn to_value(&self) -> Value {
        match self {
            Json::Null => Value::Null,
            Json::Bool(on) => Value::Bool(*on),
            Json::Number(number) => Value::Number(number.clone()),
            Json::String(text) => Value::String(text.clone()),
            Json::Array(items) => Value::Array(items.iter().map(Json::to_value).collect()),
            Json::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, value)| (key.clone(), value.to_value()))
                    .collect(),
            ),
        }
    }

    /// What `JSON.stringify(value, null, 2)` says of it.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out
    }

    fn write(&self, out: &mut String, depth: usize) {
        let indent = |out: &mut String, depth: usize| {
            out.push('\n');
            for _ in 0..depth {
                out.push_str("  ");
            }
        };
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(on) => out.push_str(if *on { "true" } else { "false" }),
            Json::Number(number) => {
                let _ = write!(out, "{number}");
            }
            Json::String(text) => out.push_str(&quoted(text)),
            Json::Array(items) if items.is_empty() => out.push_str("[]"),
            Json::Array(items) => {
                out.push('[');
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    indent(out, depth + 1);
                    item.write(out, depth + 1);
                }
                indent(out, depth);
                out.push(']');
            }
            Json::Object(entries) if entries.is_empty() => out.push_str("{}"),
            Json::Object(entries) => {
                out.push('{');
                for (at, (key, value)) in entries.iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    indent(out, depth + 1);
                    out.push_str(&quoted(key));
                    out.push_str(": ");
                    value.write(out, depth + 1);
                }
                indent(out, depth);
                out.push('}');
            }
        }
    }
}

/// A string as JSON says it: escaped as JavaScript escapes it, which is as serde escapes it.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Json, D::Error> {
        struct Reading;
        impl<'de> Visitor<'de> for Reading {
            type Value = Json;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("JSON")
            }
            fn visit_unit<E: de::Error>(self) -> Result<Json, E> {
                Ok(Json::Null)
            }
            fn visit_none<E: de::Error>(self) -> Result<Json, E> {
                Ok(Json::Null)
            }
            fn visit_bool<E: de::Error>(self, on: bool) -> Result<Json, E> {
                Ok(Json::Bool(on))
            }
            fn visit_i64<E: de::Error>(self, number: i64) -> Result<Json, E> {
                Ok(Json::Number(number.into()))
            }
            fn visit_u64<E: de::Error>(self, number: u64) -> Result<Json, E> {
                Ok(Json::Number(number.into()))
            }
            fn visit_f64<E: de::Error>(self, number: f64) -> Result<Json, E> {
                Ok(serde_json::Number::from_f64(number).map_or(Json::Null, Json::Number))
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Json, E> {
                Ok(Json::String(text.to_owned()))
            }
            fn visit_string<E: de::Error>(self, text: String) -> Result<Json, E> {
                Ok(Json::String(text))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Json::Array(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
                let mut entries: Vec<(String, Json)> = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, Json>()? {
                    // A key said twice keeps its first place and its last value, as JSON.parse keeps it.
                    match entries.iter_mut().find(|(kept, _)| *kept == key) {
                        Some(entry) => entry.1 = value,
                        None => entries.push((key, value)),
                    }
                }
                Ok(Json::Object(entries))
            }
        }
        deserializer.deserialize_any(Reading)
    }
}

/// What desktop.json holds: its keys in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept(pub Vec<(String, Json)>);

impl Kept {
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.0
            .iter()
            .find(|(kept, _)| kept == key)
            .map(|(_, value)| value)
    }

    /// A key's value as serde reads one; null where there is none.
    pub fn value(&self, key: &str) -> Value {
        self.get(key).map(Json::to_value).unwrap_or(Value::Null)
    }

    /// Keeps `value` at `key`: where the key was, or after the rest.
    pub fn set(&mut self, key: &str, value: Json) {
        match self.0.iter_mut().find(|(kept, _)| kept == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((key.to_owned(), value)),
        }
    }

    /// The file as it is written: `JSON.stringify(kept, null, 2)` and a newline.
    pub fn text(&self) -> String {
        format!("{}\n", Json::Object(self.0.clone()).pretty())
    }
}

pub fn file_in(profile: &Path) -> PathBuf {
    profile.join("desktop.json")
}

/// What the file is as it is read.
enum Read {
    Object(Kept),
    /// There, and not an object.
    Damaged,
    /// There, and the system doesn't give it now.
    Withheld(io::Error),
}

fn look(profile: &Path) -> Read {
    let bytes = match kept::read(&file_in(profile)) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Read::Object(Kept::default()),
        Err(error) => return Read::Withheld(error),
    };
    match serde_json::from_slice::<Json>(&bytes) {
        Ok(Json::Object(entries)) => Read::Object(Kept(entries)),
        _ => Read::Damaged,
    }
}

/// What the file holds, nothing where there is none, and whether it is there but couldn't be read as an object.
pub fn read_file(profile: &Path) -> (Kept, bool) {
    match look(profile) {
        Read::Object(kept) => (kept, false),
        Read::Damaged | Read::Withheld(_) => (Kept::default(), true),
    }
}

/// What the file holds, or nothing where there is none or it isn't an object.
pub fn read(profile: &Path) -> Kept {
    read_file(profile).0
}

/// One write at a time in this process, so two at once can't each keep the other's old value.
static WRITING: Mutex<()> = Mutex::new(());

/// Keeps one key, and whatever else the file holds, making the profile where there is none. A file that can't be read now is
/// left alone, as its other keys would go; one that isn't an object is put beside it first.
pub fn write(profile: &Path, key: &str, value: Json) -> io::Result<()> {
    let _one = WRITING.lock().unwrap_or_else(|held| held.into_inner());
    fs::create_dir_all(profile)?;
    let file = file_in(profile);
    let mut now = match look(profile) {
        Read::Object(kept) => kept,
        Read::Damaged => {
            kept::put_aside(&file)?;
            Kept::default()
        }
        Read::Withheld(error) => return Err(error),
    };
    now.set(key, value);
    kept::write(&file, now.text().as_bytes())
}

/// Keeps one key with a value as serde has it.
pub fn write_value(profile: &Path, key: &str, value: &Value) -> io::Result<()> {
    write(profile, key, Json::of(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_a_value_as_javascript_says_it_with_every_key_where_it_was() {
        let read: Json = serde_json::from_str(
            r#"{"zeta":1,"alpha":{"b":[1,2.5,"x"],"a":{}},"list":[],"s":"a\"\n\u0001é"}"#,
        )
        .unwrap();
        assert_eq!(
            read.pretty(),
            "{\n  \"zeta\": 1,\n  \"alpha\": {\n    \"b\": [\n      1,\n      2.5,\n      \"x\"\n    ],\n    \"a\": {}\n  },\n  \"list\": [],\n  \"s\": \"a\\\"\\n\\u0001é\"\n}"
        );
        let twice: Json = serde_json::from_str(r#"{"a":1,"b":2,"a":3}"#).unwrap();
        assert_eq!(twice.pretty(), "{\n  \"a\": 3,\n  \"b\": 2\n}");
    }

    #[test]
    fn keeps_one_key_and_the_rest_in_place_writing_the_file_whole() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        fs::create_dir_all(&profile).unwrap();
        fs::write(
            file_in(&profile),
            "{\n  \"icon\": \"ink\",\n  \"edge\": {\"place\": \"tray\"}\n}\n",
        )
        .unwrap();
        write(&profile, "keepAwake", Json::Bool(false)).unwrap();
        write(&profile, "icon", Json::String("paper".into())).unwrap();
        assert_eq!(
            fs::read_to_string(file_in(&profile)).unwrap(),
            "{\n  \"icon\": \"paper\",\n  \"edge\": {\n    \"place\": \"tray\"\n  },\n  \"keepAwake\": false\n}\n"
        );
        let left: Vec<_> = fs::read_dir(&profile)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("desktop.json")]);
        // A profile that isn't there yet is made.
        write(&dir.path().join("fresh"), "badge", Json::Bool(true)).unwrap();
        assert_eq!(
            read(&dir.path().join("fresh")).value("badge"),
            Value::Bool(true)
        );
    }

    #[test]
    fn says_when_a_file_is_there_but_isnt_an_object() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_file(dir.path()), (Kept::default(), false));
        fs::write(file_in(dir.path()), "[1]").unwrap();
        assert!(read_file(dir.path()).1);
        fs::write(file_in(dir.path()), "{not json").unwrap();
        assert!(read_file(dir.path()).1);
    }

    #[test]
    fn puts_a_damaged_file_beside_before_it_writes() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(file_in(dir.path()), "{\"icon\": \"ink\", half").unwrap();
        write(dir.path(), "badge", Json::Bool(true)).unwrap();
        assert_eq!(read(dir.path()).value("badge"), Value::Bool(true));
        let aside = (fs::read_dir(dir.path()).unwrap().flatten())
            .find(|entry| entry.file_name().to_string_lossy().contains("damaged"))
            .expect("the damaged one beside it");
        assert_eq!(
            fs::read_to_string(aside.path()).unwrap(),
            "{\"icon\": \"ink\", half"
        );
    }

    /// A folder in the file's place is there and can't be read, as a file the system withholds is, whoever runs the test.
    #[test]
    fn never_writes_over_a_file_it_cant_read() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(file_in(dir.path())).unwrap();
        assert!(read_file(dir.path()).1);
        assert!(write(dir.path(), "badge", Json::Bool(true)).is_err());
        assert!(file_in(dir.path()).is_dir());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
