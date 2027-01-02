//! Whether a text is a regular expression to JavaScript: whether `new RegExp(text, 'i')` takes it, as an automation's
//! filter asks before it is kept (`readsAsPattern`, packages/contracts/src/automations/filters.ts). The grammar is
//! ECMA-262's without the `u` flag, browsers' additions (its Annex B) with it: most of what looks wrong is read as the
//! characters it is, and only what is refused there is refused here.

use std::sync::LazyLock;

use regex::Regex;

/// Whether `new RegExp(text, 'i')` takes it.
pub fn reads(text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().collect();
    // Whether any group has a name says how `\k` reads, everywhere, so it is asked first.
    let named = Reader::new(&units, false)
        .read()
        .map(|names| !names.is_empty());
    match named {
        Some(true) => Reader::new(&units, true).read().is_some(),
        Some(false) => true,
        None => false,
    }
}

/// A group open where the reader is, or the whole pattern.
struct Open {
    /// Which disjunction it is, counted from the first.
    id: usize,
    /// Which of its alternatives is being read.
    alternative: usize,
    /// Whether the group may be repeated: all but a lookbehind.
    repeats: bool,
}

/// A group's name, and which alternative of each disjunction around it the group is in.
struct Name {
    units: Vec<u16>,
    within: Vec<(usize, usize)>,
}

struct Reader<'a> {
    units: &'a [u16],
    at: usize,
    has_names: bool,
    open: Vec<Open>,
    opened: usize,
    names: Vec<Name>,
    /// The names `\k<…>` goes back to, each of which some group has to have.
    named: Vec<Vec<u16>>,
}

/// What a class holds at one place: a character, or a set, such as `\d`, that no range is made of.
enum Of {
    One(u16),
    Set,
}

impl<'a> Reader<'a> {
    fn new(units: &'a [u16], has_names: bool) -> Self {
        Self {
            units,
            at: 0,
            has_names,
            open: vec![Open {
                id: 0,
                alternative: 0,
                repeats: false,
            }],
            opened: 0,
            names: Vec::new(),
            named: Vec::new(),
        }
    }

    fn peek(&self) -> Option<char> {
        self.ahead(0)
    }

    /// The character so many on: one of a surrogate pair's halves is no character the grammar names.
    fn ahead(&self, by: usize) -> Option<char> {
        let unit = *self.units.get(self.at + by)?;
        Some(char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn takes(&mut self, text: &str) -> bool {
        let there = text
            .chars()
            .enumerate()
            .all(|(by, c)| self.ahead(by) == Some(c));
        if there {
            self.at += text.len();
        }
        there
    }

    /// The names of its groups, where it is a pattern.
    fn read(mut self) -> Option<Vec<Name>> {
        while let Some(c) = self.peek() {
            let repeats = match c {
                '|' => {
                    self.at += 1;
                    self.open.last_mut()?.alternative += 1;
                    continue;
                }
                '(' => {
                    self.opens()?;
                    continue;
                }
                ')' => {
                    self.at += 1;
                    let closed = self.open.pop()?;
                    if self.open.is_empty() {
                        return None;
                    }
                    closed.repeats
                }
                '^' | '$' => {
                    self.at += 1;
                    false
                }
                '*' | '+' | '?' => return None,
                '{' => {
                    // A number of times with nothing before it; else the character.
                    if self.times().is_some() {
                        return None;
                    }
                    self.at += 1;
                    true
                }
                '[' => {
                    self.class()?;
                    true
                }
                '\\' => self.escape()?,
                _ => {
                    self.at += 1;
                    true
                }
            };
            self.repeated(repeats)?;
        }
        let known = |name: &Vec<u16>| self.names.iter().any(|one| one.units == *name);
        (self.open.len() == 1 && self.named.iter().all(known)).then_some(self.names)
    }

    /// How often what was just read repeats, where it says: none where it may not.
    fn repeated(&mut self, may: bool) -> Option<()> {
        let there = match self.peek() {
            Some('*' | '+' | '?') => {
                self.at += 1;
                true
            }
            Some('{') => match self.times() {
                Some((least, most, after)) => {
                    if least > most {
                        return None;
                    }
                    self.at = after;
                    true
                }
                None => false,
            },
            _ => false,
        };
        if there {
            if !may {
                return None;
            }
            self.takes("?");
        }
        Some(())
    }

    /// `{2}`, `{2,}` or `{2,5}` here: its least and most, and where it ends.
    fn times(&self) -> Option<(u32, u32, usize)> {
        let mut at = self.at + 1;
        let mut number = || {
            let mut value: Option<u32> = None;
            while let Some(digit) = (self.units.get(at))
                .and_then(|unit| char::from_u32(u32::from(*unit)))
                .and_then(|c| c.to_digit(10))
            {
                // Past what an engine counts to, one is as many as another.
                let more = value.unwrap_or(0).saturating_mul(10).saturating_add(digit);
                value = Some(more.min(i32::MAX as u32));
                at += 1;
            }
            let after = self.units.get(at).copied();
            at += 1;
            (value, after)
        };
        let (least, after) = number();
        let least = least?;
        if after == Some(u16::from(b'}')) {
            return Some((least, least, at));
        }
        if after != Some(u16::from(b',')) {
            return None;
        }
        let (most, after) = number();
        (after == Some(u16::from(b'}'))).then_some((least, most.unwrap_or(u32::MAX), at))
    }

    /// A group opens.
    fn opens(&mut self) -> Option<()> {
        self.at += 1;
        let mut repeats = true;
        let mut name = None;
        if self.takes("?") {
            if self.takes(":") || self.takes("=") || self.takes("!") {
            } else if self.takes("<=") || self.takes("<!") {
                repeats = false;
            } else if self.takes("<") {
                name = Some(self.name()?);
            } else {
                self.modifiers()?;
            }
        }
        if let Some(units) = name {
            let within: Vec<(usize, usize)> = (self.open.iter())
                .map(|open| (open.id, open.alternative))
                .collect();
            // Two groups share a name only where they can't both match: in two alternatives of one disjunction.
            let apart = |one: &Name| {
                (one.within.iter()).any(|(id, at)| {
                    within
                        .iter()
                        .any(|(other, there)| id == other && at != there)
                })
            };
            if self
                .names
                .iter()
                .any(|one| one.units == units && !apart(one))
            {
                return None;
            }
            self.names.push(Name { units, within });
        }
        self.opened += 1;
        self.open.push(Open {
            id: self.opened,
            alternative: 0,
            repeats,
        });
        Some(())
    }

    /// `i`, `m` and `s` turned on, and after a `-` off, within a group: each at most once, and at least one.
    fn modifiers(&mut self) -> Option<()> {
        let mut seen = Vec::new();
        let mut off = false;
        loop {
            let c = self.peek()?;
            self.at += 1;
            match c {
                'i' | 'm' | 's' if !seen.contains(&c) => seen.push(c),
                '-' if !off => off = true,
                ':' => return (!seen.is_empty()).then_some(()),
                _ => return None,
            }
        }
    }

    /// A name up to its `>`, where it is one.
    fn name(&mut self) -> Option<Vec<u16>> {
        let mut name = String::new();
        loop {
            let c = self.character()?;
            if c == '>' {
                return (!name.is_empty()).then(|| name.encode_utf16().collect());
            }
            let c = if c == '\\' { self.named_escape()? } else { c };
            let fits = if name.is_empty() { &STARTS } else { &CONTINUES };
            if !fits.as_ref()?.is_match(c.encode_utf8(&mut [0; 4])) {
                return None;
            }
            name.push(c);
        }
    }

    /// The whole character here, both halves of a pair, and past it.
    fn character(&mut self) -> Option<char> {
        let mut read = char::decode_utf16(self.units.get(self.at..)?.iter().copied());
        let c = read.next()?.ok()?;
        self.at += c.len_utf16();
        Some(c)
    }

    /// `\u0061`, `\u{61}` or a pair of them in a group's name.
    fn named_escape(&mut self) -> Option<char> {
        if !self.takes("u") {
            return None;
        }
        if self.takes("{") {
            let mut value: u32 = 0;
            let mut digits = 0;
            while let Some(digit) = self.peek().and_then(|c| c.to_digit(16)) {
                value = value.checked_mul(16)?.checked_add(digit)?;
                self.at += 1;
                digits += 1;
            }
            return if digits > 0 && self.takes("}") {
                char::from_u32(value)
            } else {
                None
            };
        }
        let first = self.hex(4)?;
        if let Some(c) = char::from_u32(u32::from(first)) {
            return Some(c);
        }
        let second = if self.takes("\\u") {
            self.hex(4)?
        } else {
            return None;
        };
        char::decode_utf16([first, second]).next()?.ok()
    }

    /// So many hexadecimal digits here: nothing read where there are fewer.
    fn hex(&mut self, digits: usize) -> Option<u16> {
        let mut value = 0;
        for by in 0..digits {
            value = value * 16 + self.ahead(by)?.to_digit(16)?;
        }
        self.at += digits;
        u16::try_from(value).ok()
    }

    /// An escape outside a class: whether it may be repeated.
    fn escape(&mut self) -> Option<bool> {
        self.at += 1;
        let c = self.peek()?;
        self.at += 1;
        match c {
            'b' | 'B' => return Some(false),
            'k' if self.has_names => {
                if !self.takes("<") {
                    return None;
                }
                let name = self.name()?;
                self.named.push(name);
            }
            // Everything else is a character or a set, whatever follows it: `\u`, `\x` and `\c` with nothing they take
            // after them are the letters.
            _ => {}
        }
        Some(true)
    }

    /// `[…]`: every range in it goes up.
    fn class(&mut self) -> Option<()> {
        self.at += 1;
        self.takes("^");
        loop {
            if self.takes("]") {
                return Some(());
            }
            let from = self.in_class()?;
            if self.peek()? != '-' || self.ahead(1)? == ']' {
                continue;
            }
            self.at += 1;
            let to = self.in_class()?;
            if let (Of::One(from), Of::One(to)) = (from, to)
                && from > to
            {
                return None;
            }
        }
    }

    fn in_class(&mut self) -> Option<Of> {
        let unit = *self.units.get(self.at)?;
        self.at += 1;
        if unit != u16::from(b'\\') {
            return Some(Of::One(unit));
        }
        let escaped = *self.units.get(self.at)?;
        let c = self.peek()?;
        self.at += 1;
        Some(Of::One(match c {
            'd' | 'D' | 's' | 'S' | 'w' | 'W' => return Some(Of::Set),
            'b' => 8,
            't' => 9,
            'n' => 10,
            'v' => 11,
            'f' => 12,
            'r' => 13,
            'k' if self.has_names => return None,
            'c' => match self.units.get(self.at) {
                Some(letter)
                    if self
                        .peek()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') =>
                {
                    self.at += 1;
                    letter % 32
                }
                // The backslash itself, and `c` read again after it.
                _ => {
                    self.at -= 1;
                    u16::from(b'\\')
                }
            },
            'x' => self.hex(2).unwrap_or(escaped),
            'u' => self.hex(4).unwrap_or(escaped),
            '0'..='7' => {
                let mut value = c.to_digit(8)?;
                for _ in 0..2 {
                    match self.peek().and_then(|c| c.to_digit(8)) {
                        Some(digit) if value * 8 + digit <= 0o377 => {
                            value = value * 8 + digit;
                            self.at += 1;
                        }
                        _ => break,
                    }
                }
                u16::try_from(value).ok()?
            }
            _ => escaped,
        }))
    }
}

static STARTS: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[\p{ID_Start}$_]$").ok());
static CONTINUES: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[\p{ID_Continue}$\u{200C}\u{200D}]$").ok());

#[cfg(test)]
mod tests {
    use super::reads;

    /// The rest is held to the TypeScript's answers (tests/inputs.rs). These came with Node 24, which the vectors don't ask
    /// for, as an older one may write them: its answers, by hand.
    #[test]
    fn flags_of_a_group_and_a_name_in_two_alternatives_are_read_as_node_24_reads_them() {
        let read = [
            "(?<a>x)|(?<a>y)",
            r"(?:(?<a>x)|(?<a>y))\k<a>",
            "(?:(?<a>x)|(?:(?<a>y)|(?<a>z)))",
            "(?ims:x)",
            "(?i-:x)",
            "(?-i:x)",
            "(?i-ms:x)",
        ];
        let refused = [
            "(?<a>x)(?<a>y)",
            "(?<a>x|(?<a>y))",
            "(?:(?<a>x)|y)(?<a>z)",
            "(?i-i:x)",
            "(?x:x)",
            "(?-:x)",
            "(?i-m-s:x)",
            "(?ii:x)",
            "(?i",
            "(?i-",
            "(?i)",
            "(?I:x)",
        ];
        assert!(read.iter().all(|text| reads(text)));
        assert!(!refused.iter().any(|text| reads(text)));
    }
}
