//! The pieces the generated types stand on, for what the contract's JSON form says that Rust's types don't.

use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// A number that may be Infinity or NaN, as Effect's `Schema.Number` is: the JSON form sends those three as text.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct Float(pub f64);

impl Float {
    pub fn get(self) -> f64 {
        self.0
    }
}

impl From<f64> for Float {
    fn from(number: f64) -> Self {
        Float(number)
    }
}

impl From<Float> for f64 {
    fn from(number: Float) -> Self {
        number.0
    }
}

impl Serialize for Float {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let number = self.0;
        if number.is_nan() {
            serializer.serialize_str("NaN")
        } else if number.is_infinite() {
            serializer.serialize_str(if number > 0.0 {
                "Infinity"
            } else {
                "-Infinity"
            })
        } else if number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0 {
            // A whole number, as JSON.stringify writes one: `3`, not `3.0`.
            serializer.serialize_i64(number as i64)
        } else {
            serializer.serialize_f64(number)
        }
    }
}

impl<'de> Deserialize<'de> for Float {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Reading;
        impl Visitor<'_> for Reading {
            type Value = Float;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a number, or \"Infinity\", \"-Infinity\" or \"NaN\"")
            }
            fn visit_i64<E: de::Error>(self, number: i64) -> Result<Float, E> {
                Ok(Float(number as f64))
            }
            fn visit_u64<E: de::Error>(self, number: u64) -> Result<Float, E> {
                Ok(Float(number as f64))
            }
            fn visit_f64<E: de::Error>(self, number: f64) -> Result<Float, E> {
                Ok(Float(number))
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Float, E> {
                match text {
                    "Infinity" => Ok(Float(f64::INFINITY)),
                    "-Infinity" => Ok(Float(f64::NEG_INFINITY)),
                    "NaN" => Ok(Float(f64::NAN)),
                    _ => Err(E::invalid_value(de::Unexpected::Str(text), &self)),
                }
            }
        }
        deserializer.deserialize_any(Reading)
    }
}

/// A field that can only be one literal, as a struct's tag: `Lit<{ lit::CHANGED }>` is `"Changed"`, and reads nothing
/// else. Written as `Lit` where the field's type says which.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Lit<const N: usize>;

impl<const N: usize> Lit<N> {
    /// The literal.
    pub const VALUE: &'static str = crate::generated::LITERALS[N];
    const ONLY: &'static [&'static str] = &[Self::VALUE];

    pub fn as_str(self) -> &'static str {
        Self::VALUE
    }
}

impl<const N: usize> fmt::Debug for Lit<N> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}", Self::VALUE)
    }
}

impl<const N: usize> Serialize for Lit<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(Self::VALUE)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Lit<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match literal_index(deserializer, Self::ONLY)? {
            Ok(_) => Ok(Lit),
            Err(other) => Err(de::Error::unknown_variant(&other, Self::ONLY)),
        }
    }
}

/// A flag that can only be one way, as `Schema.Literal(true)`: `Flag<true>` reads `true` and nothing else.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Flag<const B: bool>;

impl<const B: bool> fmt::Debug for Flag<B> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{B}")
    }
}

impl<const B: bool> Serialize for Flag<B> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(B)
    }
}

impl<'de, const B: bool> Deserialize<'de> for Flag<B> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? == B {
            Ok(Flag)
        } else {
            Err(de::Error::invalid_value(
                de::Unexpected::Bool(!B),
                &if B { "true" } else { "false" },
            ))
        }
    }
}

/// What can't be: a field the contract says is never there, as one member of a union leaves out what another has. It
/// reads nothing, so such a field is only ever `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Never {}

impl Serialize for Never {
    fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        match *self {}
    }
}

impl<'de> Deserialize<'de> for Never {
    fn deserialize<D: Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
        Err(de::Error::custom("the contract says nothing is here"))
    }
}

/// A payload's field that may be left out (`None`), sent as null (`Some(None)`), or given: null and left out mean
/// different things where the contract says `optional(NullOr(…))`, as null putting a setting back to its default.
pub fn tri<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Reads text as one of `known`, by its index, or gives the text where it's none of them.
pub fn literal_index<'de, D: Deserializer<'de>>(
    deserializer: D,
    known: &'static [&'static str],
) -> Result<Result<usize, String>, D::Error> {
    struct Reading(&'static [&'static str]);
    impl Visitor<'_> for Reading {
        type Value = Result<usize, String>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "one of {:?}", self.0)
        }
        fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
            Ok(self
                .0
                .iter()
                .position(|literal| *literal == text)
                .ok_or_else(|| text.to_owned()))
        }
        fn visit_string<E: de::Error>(self, text: String) -> Result<Self::Value, E> {
            Ok(self
                .0
                .iter()
                .position(|literal| *literal == text)
                .ok_or(text))
        }
    }
    deserializer.deserialize_str(Reading(known))
}

/// The text a union's member says for `key`, which tells which member it is.
pub fn tag_of<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value.get(key)?.as_str()
}
