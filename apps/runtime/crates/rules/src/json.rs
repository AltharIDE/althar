//! A tool call's input as its agent sent it: JSON with an object's fields in the order JavaScript keeps them, since the
//! first path a request names is the one its reason says. `serde_json`'s own map sorts them.

use std::collections::HashMap;
use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

/// A JSON value.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Json {
    /// `null`.
    #[default]
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, as JavaScript holds every one.
    Number(f64),
    /// A text.
    String(String),
    /// A list.
    Array(Vec<Json>),
    /// An object.
    Object(Object),
}

/// An object's fields, in the order they were written, each name once: a name written again takes the last value and
/// the first place, as `JSON.parse` has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object(Vec<(String, Json)>);

impl Object {
    /// The field of a name.
    pub fn get(&self, name: &str) -> Option<&Json> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// `Object.keys`: the names that are a list's places (`0`, `12`) first, by number, then the rest as written.
    pub fn keys(&self) -> Vec<&str> {
        let mut places: Vec<(u32, &str)> = Vec::new();
        let mut names = Vec::new();
        for (key, _) in &self.0 {
            match place(key) {
                Some(at) => places.push((at, key)),
                None => names.push(key.as_str()),
            }
        }
        places.sort_unstable();
        places
            .into_iter()
            .map(|(_, key)| key)
            .chain(names)
            .collect()
    }

    /// The fields in the order of `keys`.
    pub fn entries(&self) -> Vec<(&str, &Json)> {
        self.keys()
            .into_iter()
            .filter_map(|key| self.get(key).map(|value| (key, value)))
            .collect()
    }

    /// Whether it has no field.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// An object of these fields, each name of which comes once.
impl FromIterator<(String, Json)> for Object {
    fn from_iter<T: IntoIterator<Item = (String, Json)>>(fields: T) -> Self {
        Self(fields.into_iter().collect())
    }
}

/// The place in a list a name is, as JavaScript reads one: a whole number below 2^32 - 1, written plainly.
fn place(key: &str) -> Option<u32> {
    let plain = key == "0" || (!key.starts_with('0') && key.bytes().all(|b| b.is_ascii_digit()));
    key.parse::<u32>()
        .ok()
        .filter(|at| plain && *at != u32::MAX)
}

impl Json {
    /// The field of a name, where it is an object that has it: the runtime's `field`.
    pub fn field(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.get(name),
            _ => None,
        }
    }

    /// Its fields, where it is an object.
    pub fn object(&self) -> Option<&Object> {
        match self {
            Json::Object(fields) => Some(fields),
            _ => None,
        }
    }

    /// Its text, where it is one.
    pub fn text(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    /// Its items, where it is a list.
    pub fn array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Reading;
        impl<'de> Visitor<'de> for Reading {
            type Value = Json;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<Json, E> {
                Ok(Json::Null)
            }
            fn visit_bool<E>(self, value: bool) -> Result<Json, E> {
                Ok(Json::Bool(value))
            }
            fn visit_i64<E>(self, value: i64) -> Result<Json, E> {
                Ok(Json::Number(value as f64))
            }
            fn visit_u64<E>(self, value: u64) -> Result<Json, E> {
                Ok(Json::Number(value as f64))
            }
            fn visit_f64<E>(self, value: f64) -> Result<Json, E> {
                Ok(Json::Number(value))
            }
            fn visit_str<E>(self, value: &str) -> Result<Json, E> {
                Ok(Json::String(value.to_owned()))
            }
            fn visit_string<E>(self, value: String) -> Result<Json, E> {
                Ok(Json::String(value))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Json::Array(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
                let mut fields: Vec<(String, Json)> = Vec::new();
                let mut known: HashMap<String, usize> = HashMap::new();
                while let Some((key, value)) = map.next_entry::<String, Json>()? {
                    if let Some(field) = known.get(&key).and_then(|at| fields.get_mut(*at)) {
                        field.1 = value;
                        continue;
                    }
                    known.insert(key.clone(), fields.len());
                    fields.push((key, value));
                }
                Ok(Json::Object(Object(fields)))
            }
        }
        deserializer.deserialize_any(Reading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_fields_as_javascript_orders_them() {
        let read: Json =
            serde_json::from_str(r#"{"b":1,"10":2,"a":3,"9":4,"b":5,"01":6}"#).unwrap();
        let fields = read.object().unwrap();
        assert_eq!(fields.keys(), ["9", "10", "b", "a", "01"]);
        assert_eq!(fields.get("b"), Some(&Json::Number(5.0)));
        assert_eq!(read.field("c"), None);
    }
}
