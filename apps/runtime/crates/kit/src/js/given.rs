//! A regular expression the person wrote, read as JavaScript reads it: `new RegExp(pattern, 'i').test(text)`. Any pattern may
//! come, and any text, written to make it go back over itself for hours: it gives up after so many steps, and says so.
//!
//! The pattern is one JavaScript takes, told before it was kept (`althar_tools::takes::reads_as_pattern`), so nothing is
//! refused here for how it is written: each part is written out as `fancy-regex` has it, which can look around and go back to
//! a group, as the crate behind [`super::pattern::Pattern`] can't. JavaScript matches UTF-16 units, so text and pattern are
//! both read as units, each a character of its own ([`unit`]). Two things differ, both of a pattern that goes back to a group: a
//! group keeps what it matched the time before as what repeats it goes round again, where JavaScript forgets it; and what looks
//! behind is read forwards, where JavaScript reads it backwards, and so has a group in it only once past it.

use std::collections::HashMap;
use std::iter::{Copied, Peekable};
use std::ops::RangeInclusive;
use std::slice::Iter;
use std::sync::LazyLock;

use fancy_regex::{Regex, RegexBuilder};

use super::pattern::SPACES;

/// How many times a match may go back before it is given up.
const STEPS: usize = 200_000;

const WORD: &str = "0-9A-Za-z_";
const LINE_ENDS: &str = r"\n\r\u{2028}\u{2029}";
/// What matches nothing, and any unit.
const NOTHING: &str = "[a&&b]";
const ANYTHING: &str = "(?s:.)";

/// The halves of a character past the first 65,536.
const HALVES: RangeInclusive<u16> = 0xD800..=0xDFFF;

/// A match that took too long, or a pattern too large to try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooSlow;

/// A pattern of the person's, in any case.
#[derive(Debug)]
pub struct Given(Option<Regex>);

impl Given {
    pub fn any_case(source: &str) -> Self {
        let made = RegexBuilder::new(&Written::of(source))
            .backtrack_limit(STEPS)
            .build();
        Self(made.ok())
    }

    /// Whether it matches anywhere in the first units of a text, `most` of them.
    pub fn test(&self, text: &str, most: usize) -> Result<bool, TooSlow> {
        let regex = self.0.as_ref().ok_or(TooSlow)?;
        let text: String = text.encode_utf16().take(most).map(unit).collect();
        regex.is_match(text.as_str()).map_err(|_| TooSlow)
    }
}

/// A unit as the character it is matched as: itself, but for a half of one, which text can't hold, as one no unit can be.
fn unit(unit: u16) -> char {
    let at = u32::from(unit);
    char::from_u32(at)
        .or_else(|| char::from_u32(0x10_0000 + at))
        .unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// The unit a character is matched as.
fn unit_of(c: char) -> u16 {
    let at = u32::from(c) & 0xFFFF;
    u16::try_from(at).unwrap_or_default()
}

/// What a class holds at one place: a character, which a range may start or end at, or a set.
enum Of {
    One(char),
    Set(String),
}

/// What a pattern goes by where it is read: its flags, which a group may turn on or off within it.
#[derive(Clone, Copy)]
struct Flags {
    any_case: bool,
    by_lines: bool,
    dot_is_any: bool,
}

/// The pattern as it is written out, a part at a time.
struct Written<'a> {
    left: Peekable<Copied<Iter<'a, char>>>,
    /// Its groups in order, each its name.
    groups: Vec<Option<String>>,
    flags: Flags,
    /// The flags around each group still open, and what closes it.
    around: Vec<(Flags, &'static str)>,
    out: String,
}

impl Written<'_> {
    fn of(source: &str) -> String {
        let source: Vec<char> = source.encode_utf16().map(unit).collect();
        let mut one = Written {
            left: source.iter().copied().peekable(),
            groups: groups(&source),
            flags: Flags {
                any_case: true,
                by_lines: false,
                dot_is_any: false,
            },
            around: Vec::new(),
            out: String::with_capacity(source.len() * 3),
        };
        one.read();
        one.out
    }

    fn read(&mut self) {
        while let Some(c) = self.left.next() {
            match c {
                '\\' => self.escape(),
                '[' => self.class(),
                '(' => self.group(),
                ')' => {
                    let (flags, end) = self.around.pop().unwrap_or((self.flags, ")"));
                    self.flags = flags;
                    self.out.push_str(end);
                }
                '.' if self.flags.dot_is_any => self.out.push_str(ANYTHING),
                '.' => self.out.extend(["[^", LINE_ENDS, "]"]),
                '^' if self.flags.by_lines => {
                    self.out.extend([r"(?:\A|(?<=[", LINE_ENDS, "]))"]);
                }
                '^' => self.out.push_str(r"\A"),
                '$' if self.flags.by_lines => {
                    self.out.extend([r"(?:\z|(?=[", LINE_ENDS, "]))"]);
                }
                '$' => self.out.push_str(r"\z"),
                '{' => self.times(),
                '|' | '*' | '+' | '?' => self.out.push(c),
                c => self.one(c),
            }
        }
    }

    /// Past so many characters.
    fn skip(&mut self, count: usize) {
        self.left.by_ref().take(count).for_each(drop);
    }

    /// Those up to one, and past it.
    fn up_to(&mut self, end: char) -> String {
        self.left.by_ref().take_while(|c| *c != end).collect()
    }

    /// A character of its own.
    fn one(&mut self, c: char) {
        self.out.push('[');
        hold(&mut self.out, Of::One(c), self.flags);
        self.out.push(']');
    }

    /// `{2}`, `{2,}` or `{2,5}`; a brace that is none of them is itself.
    fn times(&mut self) {
        let mut ahead = self.left.clone();
        let rest: String = ahead.by_ref().take_while(|c| *c != '}').collect();
        let count = rest.chars().count() + 1;
        let is_closed = self.left.clone().nth(count - 1) == Some('}');
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let is_times = match rest.split_once(',') {
            None => digits(&rest),
            Some((least, most)) => digits(least) && (most.is_empty() || digits(most)),
        };
        if !is_times || !is_closed {
            return self.one('{');
        }
        self.out.extend(["{", &rest, "}"]);
        self.skip(count);
    }

    /// A group's opening. A name is only how it is gone back to, which is by its number here.
    fn group(&mut self) {
        let flags = self.flags;
        let mut end = ")";
        self.out.push('(');
        if self.left.next_if_eq(&'?').is_some() {
            end = self.kind_of_group();
        }
        self.around.push((flags, end));
    }

    /// What a group is, past its `(?`: what closes it.
    fn kind_of_group(&mut self) -> &'static str {
        let mut ahead = self.left.clone();
        match (ahead.next(), ahead.next()) {
            (Some('<'), Some(of @ ('=' | '!'))) => {
                self.skip(2);
                self.out.extend(['?', '<', of]);
            }
            (Some('<'), _) => drop(self.up_to('>')),
            // One that looks ahead may be repeated, which there only a choice may: of it, or nothing.
            (Some(of @ ('=' | '!')), _) => {
                self.skip(1);
                self.out.extend(["?:(?", if of == '=' { "=" } else { "!" }]);
                return ")|[a&&b])";
            }
            _ => {
                let mut on = true;
                for flag in self.up_to(':').chars() {
                    match flag {
                        '-' => on = false,
                        'i' => self.flags.any_case = on,
                        'm' => self.flags.by_lines = on,
                        _ => self.flags.dot_is_any = on,
                    }
                }
                self.out.push_str("?:");
            }
        }
        ")"
    }

    fn escape(&mut self) {
        match self.left.peek().copied() {
            Some('b') => {
                self.skip(1);
                self.word_edge("!", "=");
            }
            Some('B') => {
                self.skip(1);
                self.word_edge("=", "!");
            }
            Some('k') if self.groups.iter().any(Option::is_some) => {
                self.skip(2);
                let name = self.up_to('>');
                let named = self.groups.iter().enumerate();
                let named = named.filter(|(_, group)| group.as_ref() == Some(&name));
                let numbers: Vec<usize> = named.map(|(at, _)| at + 1).collect();
                for number in numbers {
                    self.back_to(number);
                }
            }
            Some('1'..='9') => {
                let digits = self.left.clone().take_while(char::is_ascii_digit);
                let digits: String = digits.collect();
                let to = digits.parse::<usize>().ok();
                if let Some(number) = to.filter(|to| *to <= self.groups.len()) {
                    self.skip(digits.len());
                    return self.back_to(number);
                }
                let one = self.escaped(false);
                self.of_an_escape(one);
            }
            _ => {
                let one = self.escaped(false);
                self.of_an_escape(one);
            }
        }
    }

    /// Where what follows a word character is one or isn't, and what follows another is the other way round.
    fn word_edge(&mut self, after_one: &str, after_none: &str) {
        let word = format!("[{WORD}]");
        let edge = format!("(?:(?<={word})(?{after_one}{word})|(?<!{word})(?{after_none}{word}))");
        self.out.push_str(&edge);
    }

    fn of_an_escape(&mut self, of: Of) {
        match of {
            Of::One(c) => self.one(c),
            Of::Set(set) => self.out.push_str(&set),
        }
    }

    /// What a group matched, again; nothing where it has matched nothing yet.
    fn back_to(&mut self, number: usize) {
        let any_case = if self.flags.any_case { "i" } else { "" };
        let again = format!(r"(?({number})(?{any_case}:\{number})|)");
        self.out.push_str(&again);
    }

    /// What follows a backslash, but for what isn't a character or a set of them.
    fn escaped(&mut self, in_class: bool) -> Of {
        let set = |of: &str, is_without: bool| {
            let without = if is_without { "^" } else { "" };
            Of::Set(format!("[{without}{of}]"))
        };
        let mut ahead = self.left.clone();
        let is_control =
            |c: char| c.is_ascii_alphabetic() || in_class && (c.is_ascii_digit() || c == '_');
        // The backslash of a `\c` that names no control is itself, and its `c` is read after it.
        let is_itself = ahead.next() == Some('c') && !ahead.next().is_some_and(is_control);
        let Some(c) = (!is_itself).then(|| self.left.next()).flatten() else {
            return Of::One('\\');
        };
        Of::One(match c {
            'd' | 'D' => return set("0-9", c == 'D'),
            'w' | 'W' => return set(WORD, c == 'W'),
            's' | 'S' => return set(SPACES, c == 'S'),
            'b' if in_class => '\u{8}',
            't' => '\t',
            'n' => '\n',
            'v' => '\u{B}',
            'f' => '\u{C}',
            'r' => '\r',
            'x' => self.hex(2).map_or('x', unit),
            'u' => self.hex(4).map_or('u', unit),
            'c' => unit(self.left.next().map_or(0, unit_of) % 32),
            '0'..='7' => self.octal(c),
            c => c,
        })
    }

    /// Up to three digits, no more than 255.
    fn octal(&mut self, first: char) -> char {
        let digit = |c: char| c.to_digit(8).and_then(|digit| u16::try_from(digit).ok());
        let mut read = digit(first).unwrap_or_default();
        for _ in 0..2 {
            let next = self.left.peek().copied().and_then(digit);
            let Some(more) = next.map(|next| read * 8 + next).filter(|to| *to <= 0o377) else {
                break;
            };
            self.skip(1);
            read = more;
        }
        unit(read)
    }

    /// So many hexadecimal digits, where they all are.
    fn hex(&mut self, count: usize) -> Option<u16> {
        let digits: String = self.left.clone().take(count).collect();
        let are_digits = digits.len() == count && digits.bytes().all(|b| b.is_ascii_hexdigit());
        let read = are_digits.then(|| u16::from_str_radix(&digits, 16).ok());
        let read = read.flatten()?;
        self.skip(count);
        Some(read)
    }

    fn class(&mut self) {
        let is_without = self.left.next_if_eq(&'^').is_some();
        let flags = self.flags;
        let mut held = String::new();
        while let Some(c) = self.left.next().filter(|c| *c != ']') {
            let from = self.in_class(c);
            let mut ahead = self.left.clone();
            let to = (ahead.next() == Some('-')).then(|| ahead.next()).flatten();
            let Some(to) = to.filter(|to| *to != ']') else {
                hold(&mut held, from, flags);
                continue;
            };
            self.skip(2);
            match (from, self.in_class(to)) {
                (Of::One(from), Of::One(to)) => range(&mut held, from, to, flags),
                (from, to) => {
                    hold(&mut held, from, flags);
                    hold(&mut held, Of::One('-'), flags);
                    hold(&mut held, to, flags);
                }
            }
        }
        match (held.is_empty(), is_without) {
            (true, true) => self.out.push_str(ANYTHING),
            (true, false) => self.out.push_str(NOTHING),
            (false, true) => self.out.extend(["[^", &held, "]"]),
            (false, false) => self.out.extend(["[", &held, "]"]),
        }
    }

    fn in_class(&mut self, c: char) -> Of {
        match c {
            '\\' => self.escaped(true),
            c => Of::One(c),
        }
    }
}

/// A pattern's groups, in the order they open.
fn groups(source: &[char]) -> Vec<Option<String>> {
    let mut found = Vec::new();
    let mut is_in_class = false;
    let mut left = source;
    while let [c, rest @ ..] = left {
        left = rest;
        match c {
            '\\' => left = rest.get(1..).unwrap_or_default(),
            '[' => is_in_class = true,
            ']' => is_in_class = false,
            '(' if !is_in_class => match rest {
                ['?', '<', '=' | '!', ..] => {}
                ['?', '<', name @ ..] => {
                    let name = name.iter().take_while(|c| **c != '>');
                    found.push(Some(name.collect()));
                }
                ['?', ..] => {}
                _ => found.push(None),
            },
            _ => {}
        }
    }
    found
}

/// The characters JavaScript's capital of which is another, by that capital.
static SMALLS: LazyLock<HashMap<char, Vec<char>>> = LazyLock::new(|| {
    let mut smalls: HashMap<char, Vec<char>> = HashMap::new();
    for c in '\0'..='\u{FFFF}' {
        let large = capital(c);
        if large != c {
            smalls.entry(large).or_default().push(c);
        }
    }
    smalls
});

/// A character's capital, as JavaScript compares without case: one of a letter that isn't ASCII is never an ASCII one.
fn capital(c: char) -> char {
    let mut capital = c.to_uppercase();
    match (capital.next(), capital.next()) {
        (Some(one), None) if c.is_ascii() || !one.is_ascii() => one,
        _ => c,
    }
}

fn hex(out: &mut String, c: char) {
    out.push_str(&format!(r"\x{{{:X}}}", u32::from(c)));
}

/// What a class holds, and what is the same in another case.
fn hold(held: &mut String, of: Of, flags: Flags) {
    match of {
        Of::Set(set) => held.push_str(&set),
        Of::One(c) if !flags.any_case => hex(held, c),
        Of::One(c) => {
            let large = capital(c);
            hex(held, large);
            for small in SMALLS.get(&large).into_iter().flatten() {
                hex(held, *small);
            }
        }
    }
}

/// A range of units, its halves of characters apart, as they are matched as others.
fn range(held: &mut String, from: char, to: char, flags: Flags) {
    let (from, to) = (unit_of(from), unit_of(to));
    let parts = [0..=HALVES.start() - 1, HALVES, HALVES.end() + 1..=u16::MAX];
    for part in parts {
        let (from, to) = (from.max(*part.start()), to.min(*part.end()));
        if from <= to {
            hex(held, unit(from));
            held.push('-');
            hex(held, unit(to));
        }
    }
    if !flags.any_case {
        return;
    }
    let is_in = |c: char| (from..=to).contains(&unit_of(c));
    for (large, smalls) in SMALLS.iter() {
        if is_in(*large) || smalls.iter().copied().any(is_in) {
            for c in std::iter::once(large).chain(smalls) {
                hex(held, *c);
            }
        }
    }
}
