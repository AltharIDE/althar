//! A command line's commands as written: words, quotes, escapes, redirects and what ends each command.

use std::collections::BTreeSet;

use serde::{Serialize, Serializer};

use super::{REDIRECTS, Words, without_quoted_heredocs};
use crate::effort::Effort;
use crate::js;

/// What ends a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Separator {
    /// `;;&`, a `case`'s arm that tries the next.
    NextArm,
    /// `;;`, a `case`'s arm.
    Arm,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `;`
    Then,
    /// `|`
    Pipe,
    /// `&`
    Background,
    /// The end of a line.
    Newline,
    /// The end of the text.
    End,
}

impl Separator {
    /// In the order the shell reads them, the longer first.
    const ALL: [Separator; 8] = [
        Separator::NextArm,
        Separator::Arm,
        Separator::And,
        Separator::Or,
        Separator::Then,
        Separator::Pipe,
        Separator::Background,
        Separator::Newline,
    ];

    /// As it is written.
    pub fn as_str(self) -> &'static str {
        match self {
            Separator::NextArm => ";;&",
            Separator::Arm => ";;",
            Separator::And => "&&",
            Separator::Or => "||",
            Separator::Then => ";",
            Separator::Pipe => "|",
            Separator::Background => "&",
            Separator::Newline => "\n",
            Separator::End => "",
        }
    }
}

impl Serialize for Separator {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// A line's commands as written.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Split {
    /// Each command's words.
    pub commands: Vec<Words>,
    /// The separator that ends each, `End` for the last.
    pub ends: Vec<Separator>,
    /// For each command, which of its words are redirect operators, not arguments that look like them (`echo '>'`).
    pub operators: Vec<BTreeSet<usize>>,
    /// For each command, which of its words the shell expands, outside quotes: a glob, braces, a variable (`../../*.ts`, `$X`).
    pub expanded: Vec<BTreeSet<usize>>,
    /// The text has parts the shell works out only when it runs: `$(…)`, backticks.
    pub opaque: bool,
    /// Parentheses outside quotes: a subshell, a function's definition (`cat () (…)`), zsh's qualifier on a pattern.
    pub grouped: bool,
    /// An expansion that can set a variable or work out arithmetic (`evaluates`).
    pub evaluated: bool,
    /// A process substitution outside quotes, `<(…)` or `>(…)`: inside quotes it is text (`git grep -E "<(a|b)"`).
    pub substituted: bool,
    /// For each command, the UTF-16 unit it starts at in the text without its quoted heredocs: just past the separator before it.
    pub starts: Vec<usize>,
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Whether the expansion at a `$` can set a variable or work out arithmetic, which can: `$[…]`, `${…}` beyond a plain
/// name (`${X:=.}`, `${a[X=1]}`, zsh's `${(e)X}`), or zsh's subscript `$a[…]`. `$X`, `${X}`, and `${X:-word}` or
/// `${X:+word}` with a word of no expansion of its own, only read.
fn evaluates(text: &str, dollar: usize) -> bool {
    let rest = text.as_bytes().get(dollar + 1..).unwrap_or(&[]);
    let at = |at: usize| rest.get(at).copied();
    let past = |from: usize, kind: fn(u8) -> bool| {
        rest.iter()
            .skip(from)
            .position(|c| !kind(*c))
            .map_or(rest.len(), |found| from + found)
    };
    match at(0) {
        Some(b'[') => true,
        // A name, or one with a default or an alternative of plain words (`${X:-none}`, `${X:+set}`), only reads: `:=` sets it.
        Some(b'{') => {
            if !at(1).is_some_and(is_name_start) {
                return true;
            }
            let mut to = past(1, is_name);
            let sign = if at(to) == Some(b':') { to + 1 } else { to };
            if matches!(at(sign), Some(b'-' | b'+')) {
                to = past(sign + 1, |c| !b"$`{}()\\".contains(&c));
            }
            at(to) != Some(b'}')
        }
        _ => {
            let name = past(0, |c| b"#=~^+".contains(&c));
            at(name).is_some_and(is_name_start) && at(past(name, is_name)) == Some(b'[')
        }
    }
}

/// Look for an innermost brace pair with a list or range separator.
fn has_brace_expansion(word: &str) -> bool {
    let mut inside = false;
    let mut separator = false;
    for (at, c) in word.bytes().enumerate() {
        match c {
            b'{' => {
                inside = true;
                separator = false;
            }
            b'}' => {
                if inside && separator {
                    return true;
                }
                inside = false;
            }
            b',' if inside => separator = true,
            b'.' if inside && js::byte(word, at + 1) == Some(b'.') => separator = true,
            _ => {}
        }
    }
    false
}

/// What is read so far.
#[derive(Default)]
struct Reading {
    split: Split,
    begun: usize,
    words: Words,
    operating: BTreeSet<usize>,
    expanding: BTreeSet<usize>,
    word: String,
    in_word: bool,
    /// The word in progress has a quoted or escaped part.
    literal: bool,
    /// The word in progress has a part the shell expands: a glob or a variable, or braces it may (`{a,b}`, not `stash@{0}`).
    expands: bool,
    braces: bool,
}

impl Reading {
    fn end_word(&mut self) {
        if self.in_word {
            if self.expands || (self.braces && has_brace_expansion(&self.word)) {
                self.expanding.insert(self.words.len());
            }
            self.words.push(std::mem::take(&mut self.word));
        }
        self.word.clear();
        self.in_word = false;
        self.literal = false;
        self.expands = false;
        self.braces = false;
    }

    fn end_command(&mut self, separator: Separator) {
        self.end_word();
        let words = std::mem::take(&mut self.words);
        let operating = std::mem::take(&mut self.operating);
        let expanding = std::mem::take(&mut self.expanding);
        if !words.is_empty() {
            self.split.commands.push(words);
            self.split.starts.push(self.begun);
            self.split.ends.push(separator);
            self.split.operators.push(operating);
            self.split.expanded.push(expanding);
        }
    }

    /// Reads what is in double quotes from a place, to the quote that closes them or the text's end.
    fn quoted(&mut self, text: &str, from: usize) -> usize {
        let mut index = from;
        while let Some(c) = js::char_at(text, index).filter(|c| *c != '"') {
            let next = js::byte(text, index + 1);
            if c == '\\'
                && let Some(escaped) = next.filter(|next| b"\"\\$`".contains(next))
            {
                self.word.push(char::from(escaped));
                index += 2;
                continue;
            }
            if c == '`' || (c == '$' && next == Some(b'(')) {
                self.split.opaque = true;
            }
            if c == '$' && evaluates(text, index) {
                self.split.evaluated = true;
            }
            self.word.push(c);
            index += c.len_utf8();
        }
        index + 1
    }

    /// Reads a redirect that starts at a place, with the stream it names (`2>&1`, `>&2`), to where the rest goes on.
    fn redirect(&mut self, text: &str, at: usize, redirect: &str) -> usize {
        // `1>file`: the descriptor belongs to the redirect, not to the arguments.
        if self.in_word
            && !self.literal
            && !self.word.is_empty()
            && self.word.bytes().all(|c| c.is_ascii_digit())
            && [">", ">>", "2>"].contains(&redirect)
        {
            self.word.clear();
            self.in_word = false;
        }
        self.end_word();
        self.operating.insert(self.words.len());
        self.words.push(redirect.to_owned());
        let index = at + redirect.len();
        let rest = js::from(text, index);
        // A redirect to another stream, not to a file.
        let stream = rest.strip_prefix('&').map_or(0, |after| {
            after
                .bytes()
                .take_while(|c| c.is_ascii_digit() || *c == b'-')
                .count()
        });
        if stream == 0 {
            return index;
        }
        self.operating.insert(self.words.len());
        self.words.push(js::slice(rest, 0, stream + 1).to_owned());
        index + stream + 1
    }
}

/// A command line's commands as written, with the separator that ends each.
pub fn split(source: &str, effort: &Effort) -> Split {
    let text = without_quoted_heredocs(source, None, effort);
    if !effort.spend(text.len()) {
        return Split::default();
    }
    let mut read = Reading::default();
    // Up to where `begun` has counted the text's units.
    let mut counted = 0;
    let mut index = 0;
    while let Some(c) = js::char_at(&text, index) {
        let after = index + c.len_utf8();
        let next = js::byte(&text, after);
        match c {
            '\'' => {
                let end = js::find_from(&text, '\'', after).unwrap_or(text.len());
                read.word.push_str(js::slice(&text, after, end));
                read.in_word = true;
                read.literal = true;
                index = end + 1;
                continue;
            }
            '"' => {
                read.in_word = true;
                read.literal = true;
                index = read.quoted(&text, after);
                continue;
            }
            '\\' => {
                let escaped = js::char_at(&text, after);
                read.word.extend(escaped);
                read.in_word = true;
                read.literal = true;
                index = after + escaped.map_or(1, char::len_utf8);
                continue;
            }
            // `$'…'`, quoted as C is, where `\'` doesn't end it: kept as written, and expanded, as the shell decodes it into other words.
            '$' if next == Some(b'\'') => {
                let mut end = after + 1;
                while let Some(c) = js::char_at(&text, end).filter(|c| *c != '\'') {
                    end += c.len_utf8();
                    if c == '\\' {
                        end += js::char_at(&text, end).map_or(0, char::len_utf8);
                    }
                }
                read.word.push('$');
                read.word.push_str(js::slice(&text, after + 1, end));
                read.in_word = true;
                read.literal = true;
                read.expands = true;
                index = end + 1;
                continue;
            }
            // A comment, from a word's start to the line's end: nothing in it runs, and what follows the line does.
            '#' if !read.in_word => {
                index = js::find_from(&text, '\n', index).unwrap_or(text.len());
                continue;
            }
            _ => {}
        }
        if c == '`' || (c == '$' && next == Some(b'(')) {
            read.split.opaque = true;
        }
        if c == '$' && evaluates(&text, index) {
            read.split.evaluated = true;
        }
        if (c == '<' || c == '>') && next == Some(b'(') {
            read.split.substituted = true;
        }
        if c == '(' || c == ')' {
            read.split.grouped = true;
        }
        let rest = js::from(&text, index);
        let separator = Separator::ALL
            .into_iter()
            .find(|each| rest.starts_with(each.as_str()))
            .filter(|each| *each != Separator::Background || !rest.starts_with("&>"));
        if let Some(separator) = separator {
            read.end_command(separator);
            index += separator.as_str().len();
            read.begun += js::len(js::slice(&text, counted, index));
            counted = index;
            continue;
        }
        if let Some(redirect) = REDIRECTS.iter().find(|each| rest.starts_with(**each)) {
            index = read.redirect(&text, index, redirect);
            continue;
        }
        index = after;
        if c == ' ' || c == '\t' {
            read.end_word();
            continue;
        }
        if "*?[$".contains(c) {
            read.expands = true;
        }
        if c == '{' {
            read.braces = true;
        }
        read.word.push(c);
        read.in_word = true;
    }
    read.end_command(Separator::End);
    read.split
}
