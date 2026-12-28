//! Laying out part of a file of JSON with comments as `jsonc-parser` 3.3.1 does: two spaces a level, from the level the
//! part's first line is at, in the line endings the file has.

use super::Edit;
use super::scanner::{Kind, Scanner, Token, is_line_end};

const INDENT: usize = 2;

/// The first line ending in a text.
fn line_ending(text: &str) -> &'static str {
    match text.find(['\r', '\n']) {
        Some(at) => match text.get(at..at + 2) {
            Some("\r\n") => "\r\n",
            _ if text.as_bytes().get(at) == Some(&b'\r') => "\r",
            _ => "\n",
        },
        None => "\n",
    }
}

/// How far in a text's first line starts, in levels.
fn level_of(text: &str) -> usize {
    let mut wide = 0;
    for byte in text.bytes() {
        match byte {
            b' ' => wide += 1,
            b'\t' => wide += INDENT,
            _ => break,
        }
    }
    wide / INDENT
}

/// Where the line that `at` is in starts and ends.
pub(super) fn line_around(text: &str, from: usize, to: usize) -> (usize, usize) {
    let bytes = text.as_bytes();
    let before = bytes.get(..from).unwrap_or_default();
    let start = before.iter().rposition(|byte| is_line_end(*byte));
    let after = bytes.get(to..).unwrap_or_default();
    let end = after.iter().position(|byte| is_line_end(*byte));
    (
        start.map_or(0, |at| at + 1),
        end.map_or(text.len(), |at| to + at),
    )
}

struct Layout<'a> {
    whole: &'a str,
    /// Where the part laid out is, and the lines around it, which are what is read.
    part: (usize, usize),
    lines: (usize, usize),
    scanner: Scanner<'a>,
    /// Whether the last token read came after a line break.
    broken: bool,
    wrong: bool,
    ending: &'static str,
    first_level: usize,
    level: isize,
    edits: Vec<Edit>,
}

impl Layout<'_> {
    fn next(&mut self) -> Token {
        self.broken = false;
        let token = loop {
            let token = self.scanner.next();
            match token.kind {
                Kind::LineBreak => self.broken = true,
                Kind::Space => {}
                _ => break token,
            }
        };
        self.wrong = token.kind == Kind::Unknown || token.wrong;
        Token {
            from: token.from + self.lines.0,
            to: token.to + self.lines.0,
            ..token
        }
    }

    fn put(&mut self, content: String, from: usize, to: usize) {
        let within = from < self.part.1 && to > self.part.0;
        if !self.wrong && within && self.whole.get(from..to) != Some(&content) {
            self.edits.push(Edit { from, to, content });
        }
    }

    fn new_line(&self) -> String {
        let level = self.first_level.saturating_add_signed(self.level);
        format!("{}{}", self.ending, " ".repeat(INDENT * level))
    }

    /// What goes between a token and the one after it, neither of them on the way to a bracket's or a brace's end.
    fn between(&mut self, first: Kind, second: Kind, after_line_comment: bool) -> Option<String> {
        let comment = matches!(second, Kind::LineComment | Kind::BlockComment);
        let space = || (!after_line_comment).then(|| " ".to_owned());
        let made = match first {
            Kind::OpenBrace | Kind::OpenBracket => {
                self.level += 1;
                Some(self.new_line())
            }
            Kind::Comma | Kind::LineComment => Some(self.new_line()),
            Kind::BlockComment if self.broken => Some(self.new_line()),
            Kind::BlockComment | Kind::Colon => space(),
            Kind::Text => (second == Kind::Colon && !after_line_comment).then(String::new),
            Kind::Plain | Kind::CloseBrace | Kind::CloseBracket => {
                if comment && !after_line_comment {
                    space()
                } else {
                    self.wrong |= !matches!(second, Kind::Comma | Kind::End);
                    None
                }
            }
            _ => {
                self.wrong = true;
                None
            }
        };
        if self.broken && comment {
            return Some(self.new_line());
        }
        made
    }

    fn laid_out(mut self) -> Vec<Edit> {
        let mut first = self.next();
        if first.kind != Kind::End {
            let indent = " ".repeat(INDENT * self.first_level);
            self.put(indent, self.lines.0, first.from);
        }
        while first.kind != Kind::End {
            let mut from = first.to;
            let mut second = self.next();
            let mut content = String::new();
            let mut after_line_comment = false;
            // A comment on the same line stays there, a space after what is before it.
            while !self.broken && matches!(second.kind, Kind::LineComment | Kind::BlockComment) {
                self.put(" ".to_owned(), from, second.from);
                from = second.to;
                after_line_comment = second.kind == Kind::LineComment;
                content = if after_line_comment {
                    self.new_line()
                } else {
                    String::new()
                };
                second = self.next();
            }
            let opens = match second.kind {
                Kind::CloseBrace => Some(Kind::OpenBrace),
                Kind::CloseBracket => Some(Kind::OpenBracket),
                _ => None,
            };
            if let Some(opens) = opens {
                if first.kind != opens {
                    self.level -= 1;
                    content = self.new_line();
                }
            } else if let Some(made) = self.between(first.kind, second.kind, after_line_comment) {
                content = made;
            }
            if second.kind == Kind::End {
                content = String::new();
            }
            self.put(content, from, second.from);
            first = second;
        }
        self.edits
    }
}

/// The edits that lay out a part of a text, in order.
pub(super) fn format(text: &str, from: usize, to: usize) -> Vec<Edit> {
    let lines = line_around(text, from, to);
    let read = text.get(lines.0..lines.1).unwrap_or_default();
    let layout = Layout {
        whole: text,
        part: (from, to),
        lines,
        scanner: Scanner::new(read),
        broken: false,
        wrong: false,
        ending: line_ending(text),
        first_level: level_of(read),
        level: 0,
        edits: Vec::new(),
    };
    layout.laid_out()
}
