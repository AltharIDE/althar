//! JSON with comments, a token at a time, as `jsonc-parser` 3.3.1 reads it (the TypeScript's own way into OpenCode's file).

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    OpenBrace,
    CloseBrace,
    OpenBracket,
    CloseBracket,
    Comma,
    Colon,
    /// A text.
    Text,
    /// `true`, `false`, `null` or a number.
    Plain,
    LineComment,
    BlockComment,
    LineBreak,
    Space,
    /// Not JSON.
    Unknown,
    End,
}

/// A token, by where it is in the text.
#[derive(Clone, Copy, Debug)]
pub(super) struct Token {
    pub kind: Kind,
    pub from: usize,
    pub to: usize,
    /// Whether it is written wrong: a text or a comment that doesn't end.
    pub wrong: bool,
}

pub(super) struct Scanner<'a> {
    text: &'a [u8],
    at: usize,
}

/// Whether a byte ends a line.
pub(super) fn is_line_end(byte: u8) -> bool {
    matches!(byte, b'\r' | b'\n')
}

impl<'a> Scanner<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text: text.as_bytes(),
            at: 0,
        }
    }

    fn past(&mut self, taken: impl Fn(u8) -> bool) {
        while self.text.get(self.at).is_some_and(|byte| taken(*byte)) {
            self.at += 1;
        }
    }

    /// The next token.
    pub fn next(&mut self) -> Token {
        let from = self.at;
        let Some(first) = self.text.get(from) else {
            return Token {
                kind: Kind::End,
                from,
                to: from,
                wrong: false,
            };
        };
        self.at += 1;
        let mut wrong = false;
        let kind = match first {
            b' ' | b'\t' => {
                self.past(|byte| matches!(byte, b' ' | b'\t'));
                Kind::Space
            }
            b'\r' | b'\n' => {
                if *first == b'\r' && self.text.get(self.at) == Some(&b'\n') {
                    self.at += 1;
                }
                Kind::LineBreak
            }
            b'{' => Kind::OpenBrace,
            b'}' => Kind::CloseBrace,
            b'[' => Kind::OpenBracket,
            b']' => Kind::CloseBracket,
            b':' => Kind::Colon,
            b',' => Kind::Comma,
            b'"' => {
                wrong = !self.past_text();
                Kind::Text
            }
            b'/' => match self.text.get(self.at) {
                Some(b'/') => {
                    self.past(|byte| !is_line_end(byte));
                    Kind::LineComment
                }
                Some(b'*') => {
                    wrong = !self.past_comment();
                    Kind::BlockComment
                }
                _ => Kind::Unknown,
            },
            b'0'..=b'9' => {
                wrong = !self.past_number();
                Kind::Plain
            }
            b'-' if self.text.get(self.at).is_some_and(u8::is_ascii_digit) => {
                self.at += 1;
                wrong = !self.past_number();
                Kind::Plain
            }
            b'-' => Kind::Unknown,
            _ => {
                self.past(|byte| !b" \t\r\n{}[]\":,/".contains(&byte));
                match self.text.get(from..self.at) {
                    Some(b"true" | b"false" | b"null") => Kind::Plain,
                    _ => Kind::Unknown,
                }
            }
        };
        Token {
            kind,
            from,
            to: self.at,
            wrong,
        }
    }

    /// Past digits; whether there were any.
    fn past_digits(&mut self) -> bool {
        let from = self.at;
        self.past(|byte| byte.is_ascii_digit());
        self.at > from
    }

    /// Past the rest of a number whose first digit is before here; whether it is whole.
    fn past_number(&mut self) -> bool {
        if self.text.get(self.at - 1) != Some(&b'0') {
            self.past_digits();
        }
        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            if !self.past_digits() {
                return false;
            }
        }
        if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.text.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            return self.past_digits();
        }
        true
    }

    /// Past the end of a text; whether it has one, and nothing wrong before it.
    fn past_text(&mut self) -> bool {
        let mut right = true;
        while let Some(byte) = self.text.get(self.at) {
            match byte {
                b'"' => {
                    self.at += 1;
                    return right;
                }
                b'\\' => {
                    let escaped = self.text.get(self.at + 1);
                    self.at = (self.at + 2).min(self.text.len());
                    right &= match escaped {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => true,
                        Some(b'u') => {
                            let to = self.at + 4;
                            while self.at < to
                                && self.text.get(self.at).is_some_and(u8::is_ascii_hexdigit)
                            {
                                self.at += 1;
                            }
                            self.at == to
                        }
                        _ => false,
                    };
                }
                byte if is_line_end(*byte) => return false,
                byte => {
                    right &= *byte >= b' ';
                    self.at += 1;
                }
            }
        }
        false
    }

    /// Past the end of a comment that starts here with its `*`; whether it has one.
    fn past_comment(&mut self) -> bool {
        let rest = self.text.get(self.at + 1..).unwrap_or_default();
        match rest.windows(2).position(|two| two == b"*/") {
            Some(end) => {
                self.at += 1 + end + 2;
                true
            }
            None => {
                self.at = self.text.len();
                false
            }
        }
    }
}
