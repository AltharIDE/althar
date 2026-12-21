//! A value of the exported stories, as JSON writes it but with objects in their source's order (which can be the
//! order a list renders in, `data/README.md`), and, once resolved, with what the tree draws (an element, a function,
//! where a decorator puts its story) set apart from plain data. Cheap to clone: what it holds is shared.
//!
//! It reads from JSON (`Deserialize`), and is read as serde reads anything (`impl Deserializer for &Value`), so a
//! component's props deserialize straight into its struct of data.

use std::{fmt, rc::Rc};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{
        self, DeserializeSeed, EnumAccess, IntoDeserializer, MapAccess, SeqAccess, Unexpected,
        VariantAccess, Visitor,
        value::{BorrowedStrDeserializer, Error},
    },
    ser::{SerializeMap, SerializeSeq},
};

/// An object's entries, in its source's order.
pub type Entries = [(Rc<str>, Value)];

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    /// A number, as JavaScript has it: ±∞ and NaN too, from `$number`.
    Number(f64),
    String(Rc<str>),
    Array(Rc<[Value]>),
    Object(Rc<Entries>),
    /// `$element`: a React element.
    Element(Rc<Element>),
    /// `$fn`: a function.
    Fn(Rc<FnRef>),
    /// `$story`: where a decorator puts the story, with any props it passes.
    Story(Option<Rc<Entries>>),
    /// `$code`: a default that isn't a literal, as its source.
    Code(Rc<str>),
    /// `$instance`: an instance of a class, with its fields where they are all plain values.
    Instance(Rc<Instance>),
    /// `$thrown`: a render that threw, and what it threw.
    Thrown(Rc<str>),
    /// `$cycle`: an object inside itself.
    Cycle,
    /// What the export writes but nothing here reads (`$bigint`, `$regexp`, …), as it is written.
    Opaque(Rc<Entries>),
}

/// A React element: a kit component (`module`), a story's own (`local`), or an HTML or SVG element, or `Fragment`.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub name: Rc<str>,
    pub kind: ElementKind,
    /// Its props, resolved; `children` among them.
    pub props: Value,
    /// A kit component's: the `display` its root has on the web (`inline-flex`, `block`, …), where the export found it.
    pub display: Option<Rc<str>>,
    /// A kit component's: the declarations of its root's CSS that place it among its parent's children (`flex: 1;
    /// min-width: 0`), where it has any.
    pub placing: Option<Rc<str>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ElementKind {
    /// HTML, SVG, or React's own `Fragment`.
    Html,
    /// What a module of the kit exports, by that module (`src/primitives/Kbd/Kbd.tsx`).
    Component(Rc<str>),
    /// A story's own component, and its first render, if the export followed it.
    Local(Option<Value>),
}

/// A function: its name, and the module that exports it where the kit does; a mock from `storybook/test`'s `fn()`,
/// by the arg it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct FnRef {
    pub name: Rc<str>,
    pub mock: bool,
    pub module: Option<Rc<str>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub class: Rc<str>,
    pub fields: Option<Value>,
}

impl Value {
    pub fn str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn f64(&self) -> Option<f64> {
        match self {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn bool(&self) -> Option<bool> {
        match self {
            Value::Bool(yes) => Some(*yes),
            _ => None,
        }
    }

    pub fn array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn entries(&self) -> Option<&Entries> {
        match self {
            Value::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn element(&self) -> Option<&Element> {
        match self {
            Value::Element(element) => Some(element),
            _ => None,
        }
    }

    /// An object's entry, by its key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries()?
            .iter()
            .find(|(own, _)| &**own == key)
            .map(|(_, value)| value)
    }

    /// What JavaScript reads as nothing: `null` (and `undefined`, which is written as null or left out).
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// An object of these entries.
    pub fn object(entries: Vec<(Rc<str>, Value)>) -> Value {
        Value::Object(entries.into())
    }

    /// What it is, in a few words, for an error.
    pub fn what(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "a boolean",
            Value::Number(_) => "a number",
            Value::String(_) => "a string",
            Value::Array(_) => "an array",
            Value::Object(_) => "an object",
            Value::Element(_) => "a React element (read it with props.node)",
            Value::Fn(_) => "a function (read it with props.handler)",
            Value::Story(_) => "the story",
            Value::Code(_) => "a default written as code",
            Value::Instance(_) => "an instance of a class",
            Value::Thrown(_) => "a render that threw",
            Value::Cycle => "an object inside itself",
            Value::Opaque(_) => "a value the gallery doesn't read",
        }
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Value {
        Value::String(text.into())
    }
}

impl Element {
    /// The module that defines it, for a kit component.
    pub fn module(&self) -> Option<&str> {
        match &self.kind {
            ElementKind::Component(module) => Some(module),
            _ => None,
        }
    }

    pub fn is_html(&self) -> bool {
        self.kind == ElementKind::Html
    }

    pub fn is_fragment(&self) -> bool {
        self.is_html() && &*self.name == "Fragment"
    }
}

/* ---- From JSON -------------------------------------------------------------------------------------------------- */

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Value, D::Error> {
        struct Reading;

        impl<'de> Visitor<'de> for Reading {
            type Value = Value;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a JSON value")
            }

            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_none<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_some<D: Deserializer<'de>>(self, inner: D) -> Result<Value, D::Error> {
                Value::deserialize(inner)
            }

            fn visit_bool<E>(self, yes: bool) -> Result<Value, E> {
                Ok(Value::Bool(yes))
            }

            fn visit_i64<E>(self, number: i64) -> Result<Value, E> {
                Ok(Value::Number(number as f64))
            }

            fn visit_u64<E>(self, number: u64) -> Result<Value, E> {
                Ok(Value::Number(number as f64))
            }

            fn visit_f64<E>(self, number: f64) -> Result<Value, E> {
                Ok(Value::Number(number))
            }

            fn visit_str<E>(self, text: &str) -> Result<Value, E> {
                Ok(Value::String(text.into()))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
                let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Value::Array(items.into()))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
                let mut entries: Vec<(Rc<str>, Value)> =
                    Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some(key) = map.next_key::<String>()? {
                    let value = map.next_value()?;
                    entries.push((key.into(), value));
                }
                Ok(Value::Object(entries.into()))
            }
        }

        deserializer.deserialize_any(Reading)
    }
}

/* ---- Read as serde reads -------------------------------------------------------------------------------------- */

/// Whether a number is an integer serde's integer types can take.
fn integer(number: f64) -> Option<i64> {
    (number.fract() == 0. && number.abs() < 9.0e15).then_some(number as i64)
}

impl<'de> Deserializer<'de> for &'de Value {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Null => visitor.visit_unit(),
            Value::Bool(yes) => visitor.visit_bool(*yes),
            Value::Number(number) => match integer(*number) {
                Some(whole) if whole >= 0 => visitor.visit_u64(whole as u64),
                Some(whole) => visitor.visit_i64(whole),
                None => visitor.visit_f64(*number),
            },
            Value::String(text) => visitor.visit_borrowed_str(text),
            Value::Array(items) => visitor.visit_seq(Items(items.iter())),
            Value::Object(entries) => visitor.visit_map(Fields {
                entries: entries.iter(),
                value: None,
            }),
            Value::Instance(instance) => match &instance.fields {
                Some(fields) => fields.deserialize_any(visitor),
                None => Err(de::Error::invalid_type(
                    Unexpected::Other(self.what()),
                    &visitor,
                )),
            },
            Value::Code(source) => visitor.visit_borrowed_str(source),
            _ => Err(de::Error::invalid_type(
                Unexpected::Other(self.what()),
                &visitor,
            )),
        }
    }

    /// A number as a float whatever it is, so ±∞ and NaN read as themselves.
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Number(number) => visitor.visit_f64(*number),
            _ => self.deserialize_any(visitor),
        }
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_f64(visitor)
    }

    /// Nothing for null, and for what isn't data (an element, a function): a component reads those with its props'
    /// own readers, so a struct of its data can leave them out as optional.
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Null
            | Value::Element(_)
            | Value::Fn(_)
            | Value::Story(_)
            | Value::Thrown(_)
            | Value::Cycle => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self {
            Value::String(name) => visitor.visit_enum(BorrowedStrDeserializer::new(name)),
            Value::Object(entries) if entries.len() == 1 => visitor.visit_enum(Variant {
                name: &entries[0].0,
                value: &entries[0].1,
            }),
            _ => Err(de::Error::invalid_type(
                Unexpected::Other(self.what()),
                &"a string or an object of one key",
            )),
        }
    }

    /// Whatever it is, for a key a struct doesn't read.
    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct identifier
    }
}

impl<'de> IntoDeserializer<'de, Error> for &'de Value {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

struct Items<'de>(std::slice::Iter<'de, Value>);

impl<'de> SeqAccess<'de> for Items<'de> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        self.0.next().map(|item| seed.deserialize(item)).transpose()
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
}

struct Fields<'de> {
    entries: std::slice::Iter<'de, (Rc<str>, Value)>,
    value: Option<&'de Value>,
}

impl<'de> MapAccess<'de> for Fields<'de> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        let Some((key, value)) = self.entries.next() else {
            return Ok(None);
        };
        self.value = Some(value);
        seed.deserialize(BorrowedStrDeserializer::new(key))
            .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        seed.deserialize(self.value.take().unwrap_or(&Value::Null))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.entries.len())
    }
}

/// An enum's variant written as an object of one key: `{ "Running": { … } }`.
struct Variant<'de> {
    name: &'de str,
    value: &'de Value,
}

impl<'de> EnumAccess<'de> for Variant<'de> {
    type Error = Error;
    type Variant = &'de Value;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, &'de Value), Error> {
        Ok((
            seed.deserialize(BorrowedStrDeserializer::new(self.name))?,
            self.value,
        ))
    }
}

impl<'de> VariantAccess<'de> for &'de Value {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        seed.deserialize(self)
    }

    fn tuple_variant<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_any(visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_any(visitor)
    }
}

/* ---- As JSON again, for the call log and for reading by eye ----------------------------------------------------- */

impl Serialize for Value {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let tag = match self {
            Value::Element(element) => Some(("$element", &*element.name)),
            Value::Fn(function) => Some(("$fn", &*function.name)),
            Value::Story(_) => Some(("$story", "")),
            Value::Code(source) => Some(("$code", &**source)),
            Value::Instance(instance) => Some(("$instance", &*instance.class)),
            Value::Thrown(thrown) => Some(("$thrown", &**thrown)),
            _ => None,
        };
        if let Some((tag, name)) = tag {
            let mut map = serializer.serialize_map(Some(1))?;
            map.serialize_entry(tag, name)?;
            return map.end();
        }
        match self {
            Value::Null | Value::Cycle => serializer.serialize_unit(),
            Value::Bool(yes) => serializer.serialize_bool(*yes),
            Value::Number(number) => match integer(*number) {
                Some(whole) => serializer.serialize_i64(whole),
                None => serializer.serialize_f64(*number),
            },
            Value::String(text) => serializer.serialize_str(text),
            Value::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items.iter() {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Value::Object(entries) | Value::Opaque(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries.iter() {
                    map.serialize_entry(&**key, value)?;
                }
                map.end()
            }
            Value::Element(_)
            | Value::Fn(_)
            | Value::Story(_)
            | Value::Code(_)
            | Value::Instance(_)
            | Value::Thrown(_) => unreachable!("written as its tag above"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde::Deserialize;

    use super::Value;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn keeps_an_objects_keys_in_their_order() {
        let value = json(r#"{ "zeta": 1, "alpha": 2, "mid": 3 }"#);
        let keys: Vec<&str> = value
            .entries()
            .unwrap()
            .iter()
            .map(|(key, _)| &**key)
            .collect();
        assert_eq!(keys, ["zeta", "alpha", "mid"]);
    }

    #[test]
    fn reads_into_a_struct_as_serde_does() {
        #[derive(Deserialize, Debug, PartialEq, Default)]
        #[serde(rename_all = "camelCase", default)]
        struct Props {
            on_fill: bool,
            size: Option<u32>,
            label: String,
            tone: Tone,
            ratio: f32,
            names: BTreeMap<String, Vec<String>>,
        }
        #[derive(Deserialize, Debug, PartialEq, Default)]
        #[serde(rename_all = "lowercase")]
        enum Tone {
            #[default]
            Info,
            Warn,
        }
        let value = json(
            r#"{ "onFill": true, "size": 12, "label": "Save", "tone": "warn", "ratio": 0.5,
                 "names": { "a": ["x"] }, "unknown": { "$element": "div" } }"#,
        );
        let props = Props::deserialize(&value).unwrap();
        assert_eq!(
            props,
            Props {
                on_fill: true,
                size: Some(12),
                label: "Save".into(),
                tone: Tone::Warn,
                ratio: 0.5,
                names: BTreeMap::from([("a".into(), vec!["x".into()])]),
            }
        );
    }

    #[test]
    fn reads_infinity_as_a_float() {
        let value = Value::Number(f64::INFINITY);
        assert_eq!(f64::deserialize(&value).unwrap(), f64::INFINITY);
        assert!(f32::deserialize(&Value::Number(f64::NAN)).unwrap().is_nan());
    }
}
