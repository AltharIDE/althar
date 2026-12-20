//! What a payload is checked against beside its type, as the contract's schemas check it: a text's length (in UTF-16
//! units, as JavaScript counts it) and pattern, a number's range, a list's length. The generated code checks each type a
//! payload reaches (`Validate`); a workspace checks a payload before its handler runs, and refuses one that fails as
//! Effect's RPC server does, saying why in Effect's words (`Invalid`'s `Display`). A client never checks: what it sends
//! the workspace judges.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::rpc::NoPayload;
use crate::wire::{Flag, Float, Lit, Never};

/// Why a payload didn't pass, and where in it, as Effect's formatter says it: `Expected a value between 0 and 500` at
/// `["limit"]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    message: String,
    /// Where, outermost first.
    path: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Key(String),
    Index(usize),
}

impl Invalid {
    pub fn new(message: impl Into<String>) -> Self {
        Invalid {
            message: message.into(),
            path: Vec::new(),
        }
    }

    /// The same, inside the field `key`.
    pub fn in_key(mut self, key: &str) -> Self {
        self.path.insert(0, Step::Key(key.to_owned()));
        self
    }

    /// The same, inside the list's item at `index`.
    pub fn in_index(mut self, index: usize) -> Self {
        self.path.insert(0, Step::Index(index));
        self
    }
}

impl fmt::Display for Invalid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)?;
        if self.path.is_empty() {
            return Ok(());
        }
        formatter.write_str("\n  at ")?;
        for step in &self.path {
            match step {
                Step::Key(key) => write!(formatter, "[{}]", Value::String(key.clone()))?,
                Step::Index(index) => write!(formatter, "[{index}]")?,
            }
        }
        Ok(())
    }
}

impl std::error::Error for Invalid {}

/// A value checked against what its schema says beside its type.
pub trait Validate {
    fn validate(&self) -> Result<(), Invalid>;

    /// Whether the JSON a payload came as is one the schema takes at all, before it is read: only what `NoPayload` reads
    /// from more than its schema takes needs to say.
    fn admits(_json: &Value) -> Result<(), Invalid> {
        Ok(())
    }
}

/// Values the schema says nothing more of than their type.
macro_rules! unchecked {
    ($($ty:ty),* $(,)?) => {
        $(impl Validate for $ty {
            fn validate(&self) -> Result<(), Invalid> {
                Ok(())
            }
        })*
    };
}

unchecked!(String, bool, i64, f64, Float, (), Value, Map<String, Value>, Never);

impl<const N: usize> Validate for Lit<N> {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

impl<const B: bool> Validate for Flag<B> {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

/// An empty struct's schema takes any value but null, which `NoPayload` reads from too.
impl Validate for NoPayload {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }

    fn admits(json: &Value) -> Result<(), Invalid> {
        if json.is_null() {
            return Err(Invalid::new("Expected object"));
        }
        Ok(())
    }
}

impl<T: Validate> Validate for Box<T> {
    fn validate(&self) -> Result<(), Invalid> {
        (**self).validate()
    }
}

impl<T: Validate> Validate for Option<T> {
    fn validate(&self) -> Result<(), Invalid> {
        self.as_ref().map_or(Ok(()), Validate::validate)
    }
}

impl<T: Validate> Validate for Vec<T> {
    fn validate(&self) -> Result<(), Invalid> {
        check::each(self, Validate::validate)
    }
}

impl<T: Validate> Validate for BTreeMap<String, T> {
    fn validate(&self) -> Result<(), Invalid> {
        check::entries(self, Validate::validate)
    }
}

/// A pattern a text is checked against: as JavaScript says it, for the message, and compiled for Rust the first time
/// it's needed.
pub struct Pattern {
    source: &'static str,
    compiled: LazyLock<Regex, fn() -> Regex>,
}

impl Pattern {
    /// `rust` is a function rather than its text so the static compiles it lazily; the generator wrote it, and its test
    /// compiles each.
    pub const fn new(source: &'static str, compiled: fn() -> Regex) -> Self {
        Pattern {
            source,
            compiled: LazyLock::new(compiled),
        }
    }

    pub fn source(&self) -> &'static str {
        self.source
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.compiled.is_match(text)
    }
}

/// Compiles a pattern the generator wrote, which its test holds to compiling.
pub fn compile(rust: &str) -> Regex {
    Regex::new(rust)
        .unwrap_or_else(|error| panic!("a generated pattern that doesn't compile: {error}"))
}

/// The checks the generated code makes, each failing in Effect's words for it.
pub mod check {
    use std::collections::BTreeMap;

    use super::{Invalid, Pattern};

    /// A text's length as JavaScript counts it: in UTF-16 units.
    fn length(text: &str) -> usize {
        text.encode_utf16().count()
    }

    pub fn min_length(text: &str, minimum: usize, message: &'static str) -> Result<(), Invalid> {
        if length(text) < minimum {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn max_length(text: &str, maximum: usize, message: &'static str) -> Result<(), Invalid> {
        if length(text) > maximum {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn pattern(text: &str, pattern: &Pattern) -> Result<(), Invalid> {
        if !pattern.is_match(text) {
            return Err(Invalid::new(format!(
                "Expected a string matching the RegExp {}",
                pattern.source()
            )));
        }
        Ok(())
    }

    pub fn min_items(count: usize, minimum: usize, message: &'static str) -> Result<(), Invalid> {
        if count < minimum {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn max_items(count: usize, maximum: usize, message: &'static str) -> Result<(), Invalid> {
        if count > maximum {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    // NaN passes a range as it does in JavaScript, where every comparison with it is false.

    pub fn between(
        number: f64,
        minimum: f64,
        maximum: f64,
        message: &'static str,
    ) -> Result<(), Invalid> {
        if number < minimum || number > maximum {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn at_least(number: f64, minimum: f64, message: &'static str) -> Result<(), Invalid> {
        if number < minimum {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn at_most(number: f64, maximum: f64, message: &'static str) -> Result<(), Invalid> {
        if number > maximum {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn above(number: f64, bound: f64, message: &'static str) -> Result<(), Invalid> {
        if number <= bound {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn below(number: f64, bound: f64, message: &'static str) -> Result<(), Invalid> {
        if number >= bound {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    pub fn one_of(number: i64, values: &[i64], message: &'static str) -> Result<(), Invalid> {
        if !values.contains(&number) {
            return Err(Invalid::new(message));
        }
        Ok(())
    }

    /// Checks what's in a field, a failure said inside it.
    pub fn at(key: &str, check: impl FnOnce() -> Result<(), Invalid>) -> Result<(), Invalid> {
        check().map_err(|invalid| invalid.in_key(key))
    }

    /// Checks each item of a list, a failure said at its index.
    pub fn each<T>(
        items: &[T],
        mut check: impl FnMut(&T) -> Result<(), Invalid>,
    ) -> Result<(), Invalid> {
        for (index, item) in items.iter().enumerate() {
            check(item).map_err(|invalid| invalid.in_index(index))?;
        }
        Ok(())
    }

    /// Checks each value of a record, a failure said at its key.
    pub fn entries<T>(
        entries: &BTreeMap<String, T>,
        mut check: impl FnMut(&T) -> Result<(), Invalid>,
    ) -> Result<(), Invalid> {
        for (key, value) in entries {
            check(value).map_err(|invalid| invalid.in_key(key))?;
        }
        Ok(())
    }
}
