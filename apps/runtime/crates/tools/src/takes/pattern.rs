//! The few patterns a tool's input is checked against, each as JavaScript's RegExp has it, on the `regex` crate.

use regex::Regex;
use serde::Deserialize;
use serde::de::{Deserializer, Error};

/// What JavaScript's `\s` matches, inside a class.
const SPACES: &str =
    r"\t-\r \u{A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";

/// A pattern, read from its JavaScript source.
#[derive(Debug)]
pub struct Pattern(Regex);

impl Pattern {
    /// The pattern of a source with no flags: none where it uses an escape not known here to mean the same.
    fn of(source: &str) -> Option<Self> {
        let mut written = String::new();
        let mut from = source.chars();
        while let Some(c) = from.next() {
            if c != '\\' {
                written.push(c);
                continue;
            }
            match from.next()? {
                'd' => written.push_str("[0-9]"),
                'S' => {
                    written.push_str("[^");
                    written.push_str(SPACES);
                    written.push(']');
                }
                '0' => written.push_str(r"\x00"),
                escaped if escaped.is_ascii_punctuation() => written.extend(['\\', escaped]),
                _ => return None,
            }
        }
        Regex::new(&written).ok().map(Self)
    }

    /// `pattern.test(text)`.
    pub fn test(&self, text: &str) -> bool {
        self.0.is_match(text)
    }
}

impl<'de> Deserialize<'de> for Pattern {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let source = String::deserialize(deserializer)?;
        Pattern::of(&source)
            .ok_or_else(|| D::Error::custom(format!("a pattern not read here: {source}")))
    }
}
