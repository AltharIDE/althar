//! One string found in a JSON text by its path, without the rest of it ever being built: how a token is taken out of a
//! file that holds others.

use serde_json::Value;

use super::pairs::PathStep;
use crate::json;
use crate::secret::Secret;

/// A key longer than this cannot be on a path, so it is not kept to compare.
const LONGEST_KEY: usize = 128;

struct Frame {
    array: bool,
    key: Option<String>,
}

/// What a string being read is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Nothing,
    Key,
    Wanted,
    /// Passed over, not kept.
    Other,
}

/// What feeding the next piece of JSON found.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fed {
    /// More is needed.
    More,
    /// The string, or that there is none.
    Done(Option<Secret>),
}

/// A reader of JSON fed in pieces, looking for the one string at a path. Only keys short enough to be on the path, and
/// the one string wanted, are ever held; every other value is passed over, not built.
pub(super) struct StringFinder<'a> {
    path: &'a [PathStep],
    stack: Vec<Frame>,
    reading: Reading,
    escaped: bool,
    had_escape: bool,
    /// The characters of the string being read, and how many: none once it is too long to be a key.
    held: Option<(String, usize)>,
    after_colon: bool,
}

impl PathStep {
    fn matches(&self, key: Option<&str>) -> bool {
        key.is_some_and(|key| match self {
            PathStep::Key(own) => key == own,
            PathStep::Starts { starts_with } => key.starts_with(starts_with.as_str()),
        })
    }
}

impl<'a> StringFinder<'a> {
    pub fn new(path: &'a [PathStep]) -> Self {
        Self {
            path,
            stack: Vec::new(),
            reading: Reading::Nothing,
            escaped: false,
            had_escape: false,
            held: None,
            after_colon: false,
        }
    }

    fn on_path(&self) -> bool {
        self.stack.len() == self.path.len()
            && self
                .stack
                .iter()
                .zip(self.path)
                .all(|(frame, step)| !frame.array && step.matches(frame.key.as_deref()))
    }

    /// The next piece; nothing is fed once it is done.
    pub fn feed(&mut self, piece: &str) -> Fed {
        for ch in piece.chars() {
            if self.reading != Reading::Nothing {
                if let Some(value) = self.in_string(ch) {
                    return Fed::Done(value);
                }
                continue;
            }
            match ch {
                ' ' | '\n' | '\r' | '\t' => {}
                '"' => self.open_string(),
                '{' | '[' => {
                    self.stack.push(Frame {
                        array: ch == '[',
                        key: None,
                    });
                    self.after_colon = false;
                }
                '}' | ']' => {
                    self.stack.pop();
                    self.after_colon = false;
                }
                ':' => self.after_colon = true,
                ',' => self.after_colon = false,
                // The wanted value is a number, true, false or null.
                _ if self.after_colon && self.on_path() => return Fed::Done(None),
                _ => {}
            }
        }
        Fed::More
    }

    fn open_string(&mut self) {
        self.had_escape = false;
        self.reading = if !self.after_colon && self.stack.last().is_some_and(|top| !top.array) {
            Reading::Key
        } else if self.after_colon && self.on_path() {
            Reading::Wanted
        } else {
            Reading::Other
        };
        self.held = (self.reading != Reading::Other).then(Default::default);
    }

    /// The next character of a string: what was found, where it ends the one wanted.
    fn in_string(&mut self, ch: char) -> Option<Option<Secret>> {
        if self.escaped {
            self.escaped = false;
            self.had_escape = true;
        } else if ch == '\\' {
            self.escaped = true;
        } else if ch == '"' {
            return self.close_string();
        }
        if let Some((text, count)) = &mut self.held {
            text.push(ch);
            *count += 1;
            // Its closing quote counts as one.
            if self.reading == Reading::Key && *count >= LONGEST_KEY {
                self.held = None;
            }
        }
        None
    }

    fn close_string(&mut self) -> Option<Option<Secret>> {
        let text = self.held.take().map(|(text, _)| text);
        let read = std::mem::replace(&mut self.reading, Reading::Nothing);
        match read {
            Reading::Key => {
                // A key with an escape in it is never on the path.
                let key = text.filter(|_| !self.had_escape);
                if let Some(top) = self.stack.last_mut() {
                    top.key = key;
                }
                None
            }
            Reading::Wanted => {
                let value = text.and_then(|text| json::parse(&format!("\"{text}\"")).ok());
                Some(match value {
                    Some(Value::String(value)) if !value.is_empty() => Some(Secret::new(value)),
                    _ => None,
                })
            }
            _ => {
                self.after_colon = false;
                None
            }
        }
    }
}

/// The string at a path in a JSON text.
pub(super) fn extract_string(text: &str, path: &[PathStep]) -> Option<Secret> {
    match StringFinder::new(path).feed(text) {
        Fed::Done(value) => value,
        Fed::More => None,
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize as _;

    use super::*;

    /// What the TypeScript finds in each (`usageVectors.test.ts`), cut anywhere.
    #[test]
    fn finds_what_the_typescript_does_however_the_text_is_cut() {
        let cases = json::parse(include_str!("../../tests/vectors/credentials.json"));
        let cases = cases.expect("the vectors are JSON");
        let cases = cases.as_array().expect("cases");
        assert!(cases.len() > 20);
        for case in cases {
            let input = &case["input"];
            let text = input["text"].as_str().expect("a text");
            let path = Vec::<PathStep>::deserialize(&input["path"]).expect("a path");
            let expected = case["output"].as_str().map(Secret::new);
            for size in [1, 2, 3, 7, 50, usize::MAX] {
                let letters: Vec<char> = text.chars().collect();
                let mut finder = StringFinder::new(&path);
                let mut found = None;
                for piece in letters.chunks(size) {
                    if let Fed::Done(value) = finder.feed(&piece.iter().collect::<String>()) {
                        found = value;
                        break;
                    }
                }
                let said = found.as_ref().map(Secret::told);
                assert_eq!(
                    said,
                    expected.as_ref().map(Secret::told),
                    "{text} by {size}"
                );
            }
        }
    }
}
