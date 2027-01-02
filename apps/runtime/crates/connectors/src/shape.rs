//! What an answer has to be to be read: its fields, each of its kind, with everything else in it left alone. An answer that
//! isn't so is said as the TypeScript's schemas say it, by the first thing wrong and where it is, and never by a value in
//! it, which may be a secret.
//!
//! A shape is a struct written with `shape!`: `name: String` must be there; `name?: String` may be left out, but isn't null;
//! `name: Option<String>` may be null, but must be there; and `name?: Option<String>` may be either.

use std::fmt::Write as _;

use serde_json::Value;

use crate::json::{Fields, Num, entries};

/// What is wrong with an answer, and where: one thing, or, where it could have been either of two, why it is neither.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Misread(Vec<Wrong>);

/// One thing wrong, and its place.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Wrong {
    said: String,
    at: String,
}

impl Misread {
    pub(crate) fn of(said: impl Into<String>) -> Self {
        Self(vec![Wrong {
            said: said.into(),
            at: String::new(),
        }])
    }

    fn within(mut self, place: &str) -> Self {
        for wrong in &mut self.0 {
            wrong.at.insert_str(0, place);
        }
        self
    }

    fn and(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }
}

impl std::fmt::Display for Misread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, Wrong { said, at }) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str("\n")?;
            }
            f.write_str(said)?;
            if !at.is_empty() {
                write!(f, "\n  at {at}")?;
            }
        }
        Ok(())
    }
}

/// Something an answer, or a part of one, can be read as.
pub trait Shape: Sized {
    /// What it is, as an answer that isn't is told of it: `string`, `object | null`.
    fn named() -> String;

    /// Whether a value is of this kind at all, whatever is in it.
    fn is(value: &Value) -> bool;

    /// Reads a value of this kind.
    fn inside(value: &Value) -> Result<Self, Misread>;

    /// Reads a value.
    fn read(value: &Value) -> Result<Self, Misread> {
        if Self::is(value) {
            Self::inside(value)
        } else {
            Err(Misread::of(format!("Expected {}", Self::named())))
        }
    }

    /// Reads a value, or nothing where it isn't so.
    fn fits(value: &Value) -> Option<Self> {
        Self::read(value).ok()
    }
}

fn place(name: &str) -> String {
    let mut at = String::new();
    // Writing to a text can't fail.
    let _ = write!(at, "[\"{name}\"]");
    at
}

/// A field that must be there.
pub fn needed<T: Shape>(fields: &Fields, name: &str) -> Result<T, Misread> {
    let read = match fields.get(name) {
        Some(value) => T::read(value),
        None => Err(Misread::of("Missing key")),
    };
    read.map_err(|wrong| wrong.within(&place(name)))
}

/// A field that may be left out.
pub fn left_out<T: Shape>(fields: &Fields, name: &str) -> Result<Option<T>, Misread> {
    let Some(value) = fields.get(name) else {
        return Ok(None);
    };
    let read = if T::is(value) {
        T::inside(value).map(Some)
    } else {
        Err(Misread::of(format!("Expected {} | undefined", T::named())))
    };
    read.map_err(|wrong| wrong.within(&place(name)))
}

macro_rules! plain {
    ($($kind:ty, $name:literal, $is:expr, $value:ident => $read:expr;)*) => {
        $(impl Shape for $kind {
            fn named() -> String {
                $name.to_owned()
            }
            fn is(value: &Value) -> bool {
                $is(value)
            }
            fn inside($value: &Value) -> Result<Self, Misread> {
                $read.ok_or_else(|| Misread::of(concat!("Expected ", $name)))
            }
        })*
    };
}

plain! {
    String, "string", Value::is_string, value => value.as_str().map(str::to_owned);
    bool, "boolean", Value::is_boolean, value => value.as_bool();
    Num, "number", Value::is_number, value => value.as_f64().map(Num);
    Value, "unknown", |_: &Value| true, value => Some(value.clone());
    (), "null", Value::is_null, value => value.as_null();
    Fields, "object", Value::is_object, value => value.as_object().cloned();
}

impl<T: Shape> Shape for Option<T> {
    fn named() -> String {
        format!("{} | null", T::named())
    }

    fn is(value: &Value) -> bool {
        value.is_null() || T::is(value)
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        if value.is_null() {
            Ok(None)
        } else {
            T::inside(value).map(Some)
        }
    }
}

impl<T: Shape> Shape for Vec<T> {
    fn named() -> String {
        "array".to_owned()
    }

    fn is(value: &Value) -> bool {
        value.is_array()
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let all = value.as_array().map(Vec::as_slice).unwrap_or_default();
        let read = |(at, one)| T::read(one).map_err(|wrong| wrong.within(&format!("[{at}]")));
        all.iter().enumerate().map(read).collect()
    }
}

impl<T: Shape> Shape for Box<T> {
    fn named() -> String {
        T::named()
    }

    fn is(value: &Value) -> bool {
        T::is(value)
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        T::inside(value).map(Self::new)
    }
}

/// An object whose every field is of one kind, in JavaScript's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Each<T>(pub Vec<(String, T)>);

impl<T> Each<T> {
    /// The value of a name.
    pub fn get(&self, name: &str) -> Option<&T> {
        self.0
            .iter()
            .find_map(|(one, value)| (one == name).then_some(value))
    }
}

impl<T: Shape> Shape for Each<T> {
    fn named() -> String {
        "object".to_owned()
    }

    fn is(value: &Value) -> bool {
        value.is_object()
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let fields = value.as_object().map(entries).unwrap_or_default();
        let read = |(name, one): (&str, &Value)| match T::read(one) {
            Ok(one) => Ok((name.to_owned(), one)),
            Err(wrong) => Err(wrong.within(&place(name))),
        };
        fields
            .into_iter()
            .map(read)
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

/// One of two kinds, the first that a value is.
#[derive(Clone, Debug, PartialEq)]
pub enum Either<A, B> {
    /// The first.
    A(A),
    /// The second.
    B(B),
}

impl<A: Shape, B: Shape> Shape for Either<A, B> {
    fn named() -> String {
        let (first, second) = (A::named(), B::named());
        if first == second {
            return first;
        }
        format!("{first} | {second}")
    }

    fn is(value: &Value) -> bool {
        A::is(value) || B::is(value)
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        if !A::is(value) {
            return B::inside(value).map(Self::B);
        }
        A::inside(value).map(Self::A).or_else(|wrong| {
            if !B::is(value) {
                return Err(wrong);
            }
            let other = B::inside(value).map(Self::B);
            other.map_err(|other| wrong.and(other))
        })
    }
}

/// Structs an answer is read as, field by field in the order written, each of them as this module's head says.
macro_rules! shape {
    ($($(#[$about:meta])* $seen:vis struct $name:ident { $($fields:tt)* })*) => {
        $($crate::shape::shape!(@ [$(#[$about])*] [$seen] $name {} $($fields)* ,);)*
    };
    (@ $about:tt $seen:tt $name:ident {$($done:tt)*} $field:ident ($key:literal) ?: $kind:ty, $($rest:tt)*) => {
        $crate::shape::shape!(@ $about $seen $name {$($done)* {$field, $key, Option<$kind>, left_out}} $($rest)*);
    };
    (@ $about:tt $seen:tt $name:ident {$($done:tt)*} $field:ident ($key:literal) : $kind:ty, $($rest:tt)*) => {
        $crate::shape::shape!(@ $about $seen $name {$($done)* {$field, $key, $kind, needed}} $($rest)*);
    };
    (@ $about:tt $seen:tt $name:ident {$($done:tt)*} $field:ident ?: $kind:ty, $($rest:tt)*) => {
        $crate::shape::shape!(@ $about $seen $name {$($done)* {$field, stringify!($field), Option<$kind>, left_out}} $($rest)*);
    };
    (@ $about:tt $seen:tt $name:ident {$($done:tt)*} $field:ident : $kind:ty, $($rest:tt)*) => {
        $crate::shape::shape!(@ $about $seen $name {$($done)* {$field, stringify!($field), $kind, needed}} $($rest)*);
    };
    // The comma after the last, which is written or not.
    (@ [$(#[$about:meta])*] [$seen:vis] $name:ident {$({$field:ident, $key:expr, $kind:ty, $how:ident})*} $(,)?) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq)]
        $seen struct $name { $(pub $field: $kind,)* }

        impl $crate::shape::Shape for $name {
            fn named() -> String {
                "object".to_owned()
            }

            fn is(value: &serde_json::Value) -> bool {
                value.is_object()
            }

            fn inside(value: &serde_json::Value) -> Result<Self, $crate::shape::Misread> {
                let Some(fields) = value.as_object() else {
                    return Err($crate::shape::Misread::unknown::<Self>());
                };
                Ok(Self { $($field: $crate::shape::$how(fields, $key)?,)* })
            }
        }
    };
}
pub(crate) use shape;

impl Misread {
    /// A value that is none a shape has.
    pub(crate) fn unknown<T: Shape>() -> Self {
        Self::of(format!("Expected {}", T::named()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    shape! {
        struct Inner { f: String, }
        struct Outer {
            a: String,
            kind("type")?: Num,
            c: Option<Inner>,
            d?: Option<Vec<Inner>>,
        }
    }

    fn wrong(value: &Value) -> String {
        Outer::read(value).expect_err("a misread").to_string()
    }

    #[test]
    fn says_what_is_wrong_as_the_typescripts_schemas_do() {
        assert_eq!(wrong(&json!([])), "Expected object");
        assert_eq!(wrong(&json!({})), "Missing key\n  at [\"a\"]");
        assert_eq!(wrong(&json!({"a": 1})), "Expected string\n  at [\"a\"]");
        assert_eq!(
            wrong(&json!({"a": "", "type": null})),
            "Expected number | undefined\n  at [\"type\"]"
        );
        assert_eq!(
            wrong(&json!({"a": "", "c": 1})),
            "Expected object | null\n  at [\"c\"]"
        );
        assert_eq!(
            wrong(&json!({"a": "", "c": null, "d": 1})),
            "Expected array | null | undefined\n  at [\"d\"]"
        );
        assert_eq!(
            wrong(&json!({"a": "", "c": null, "d": [{"f": ""}, {"f": 2}]})),
            "Expected string\n  at [\"d\"][1][\"f\"]"
        );
    }

    #[test]
    fn says_why_a_value_is_neither_of_two_kinds() {
        let wrong = |value| Either::<Inner, Outer>::read(&value).map_err(|wrong| wrong.to_string());
        let either = "Missing key\n  at [\"f\"]\nExpected string\n  at [\"a\"]";
        assert_eq!(wrong(json!({"a": 1})), Err(either.to_owned()));
        assert_eq!(wrong(json!(1)), Err("Expected object".to_owned()));
        let second = wrong(json!({"a": "", "c": null}));
        assert!(matches!(second, Ok(Either::B(_))));
    }

    #[test]
    fn reads_what_is_there_and_leaves_the_rest() {
        let read = Outer::read(&json!({"a": "x", "type": 2, "c": {"f": "y"}, "more": 1}));
        let read = read.expect("read");
        assert_eq!(read.kind, Some(Num(2.0)));
        assert_eq!(read.c.map(|inner| inner.f).as_deref(), Some("y"));
        assert_eq!((read.a.as_str(), read.d), ("x", None));
    }
}
