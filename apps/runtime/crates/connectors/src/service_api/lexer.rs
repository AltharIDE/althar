//! GraphQL's words: a query read token by token, refused in the words graphql-js has, which the TypeScript reads one with.

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The end.
    End,
    /// One of `! $ & ( ) ... : = @ [ ] { | }`.
    Mark(&'static str),
    /// A name.
    Name,
    /// A whole number.
    Int,
    /// Any other number.
    Float,
    /// A string.
    Text,
    /// One between `"""`.
    Block,
}

/// A token, and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token {
    pub(super) kind: Kind,
    pub(super) value: String,
}

impl Token {
    fn mark(mark: &'static str) -> Self {
        Self {
            kind: Kind::Mark(mark),
            value: String::new(),
        }
    }

    /// It as an error names it.
    pub(super) fn named(&self) -> String {
        let kind = match self.kind {
            Kind::End => return "<EOF>".to_owned(),
            Kind::Mark(mark) => return format!("\"{mark}\""),
            Kind::Name => "Name",
            Kind::Int => "Int",
            Kind::Float => "Float",
            Kind::Text => "String",
            Kind::Block => "BlockString",
        };
        format!("{kind} \"{}\"", self.value)
    }
}

/// Reads a query's tokens, one at a time.
pub(super) struct Lexer {
    text: Vec<char>,
    at: usize,
}

const MARKS: [&str; 13] = [
    "!", "$", "&", "(", ")", ":", "=", "@", "[", "]", "{", "|", "}",
];

fn starts_name(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

fn is_digit(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_digit())
}

/// A character as an error shows it.
fn shown(c: Option<char>) -> String {
    match c {
        None => "<EOF>".to_owned(),
        Some('"') => "'\"'".to_owned(),
        Some(c @ ' '..='~') => format!("\"{c}\""),
        Some(c) => format!("U+{:04X}", u32::from(c)),
    }
}

impl Lexer {
    pub(super) fn new(text: &str) -> Self {
        Self {
            text: text.chars().collect(),
            at: 0,
        }
    }

    fn peek(&self, ahead: usize) -> Option<char> {
        self.text.get(self.at + ahead).copied()
    }

    fn starts(&self, with: &str) -> bool {
        with.chars()
            .enumerate()
            .all(|(at, c)| self.peek(at) == Some(c))
    }

    fn since(&self, start: usize) -> String {
        self.text
            .get(start..self.at)
            .into_iter()
            .flatten()
            .collect()
    }

    /// The next token, or why there is none.
    pub(super) fn next(&mut self) -> Result<Token, String> {
        while let Some(c) = self.peek(0) {
            match c {
                '\u{feff}' | '\t' | ' ' | ',' | '\n' | '\r' => self.at += 1,
                '#' => {
                    while !matches!(self.peek(0), None | Some('\n' | '\r')) {
                        self.at += 1;
                    }
                }
                '"' if self.starts("\"\"\"") => return self.block(),
                '"' => return self.string(),
                '-' | '0'..='9' => return self.number(),
                _ if starts_name(Some(c)) => return Ok(self.name()),
                _ => return self.mark(c),
            }
        }
        Ok(Token {
            kind: Kind::End,
            value: String::new(),
        })
    }

    fn mark(&mut self, c: char) -> Result<Token, String> {
        if self.starts("...") {
            self.at += 3;
            return Ok(Token::mark("..."));
        }
        if let Some(mark) = MARKS.into_iter().find(|mark| mark.starts_with(c)) {
            self.at += 1;
            return Ok(Token::mark(mark));
        }
        Err(if c == '\'' {
            "Unexpected single quote character ('), did you mean to use a double quote (\")?"
                .to_owned()
        } else {
            format!("Unexpected character: {}.", shown(Some(c)))
        })
    }

    fn name(&mut self) -> Token {
        let start = self.at;
        while starts_name(self.peek(0)) || is_digit(self.peek(0)) {
            self.at += 1;
        }
        Token {
            kind: Kind::Name,
            value: self.since(start),
        }
    }

    fn not_a_digit(&self) -> String {
        let got = shown(self.peek(0));
        format!("Invalid number, expected digit but got: {got}.")
    }

    fn digits(&mut self) -> Result<(), String> {
        if !is_digit(self.peek(0)) {
            return Err(self.not_a_digit());
        }
        while is_digit(self.peek(0)) {
            self.at += 1;
        }
        Ok(())
    }

    fn number(&mut self) -> Result<Token, String> {
        let start = self.at;
        let mut kind = Kind::Int;
        if self.peek(0) == Some('-') {
            self.at += 1;
        }
        if self.peek(0) == Some('0') {
            self.at += 1;
            if is_digit(self.peek(0)) {
                let got = shown(self.peek(0));
                return Err(format!("Invalid number, unexpected digit after 0: {got}."));
            }
        } else {
            self.digits()?;
        }
        if self.peek(0) == Some('.') {
            kind = Kind::Float;
            self.at += 1;
            self.digits()?;
        }
        if matches!(self.peek(0), Some('e' | 'E')) {
            kind = Kind::Float;
            self.at += 1;
            if matches!(self.peek(0), Some('+' | '-')) {
                self.at += 1;
            }
            self.digits()?;
        }
        if self.peek(0) == Some('.') || starts_name(self.peek(0)) {
            return Err(self.not_a_digit());
        }
        Ok(Token {
            kind,
            value: self.since(start),
        })
    }

    fn string(&mut self) -> Result<Token, String> {
        self.at += 1;
        let mut value = String::new();
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.at += 1;
                    return Ok(Token {
                        kind: Kind::Text,
                        value,
                    });
                }
                '\\' => value.push(self.escaped()?),
                '\n' | '\r' => break,
                c => {
                    value.push(c);
                    self.at += 1;
                }
            }
        }
        Err("Unterminated string.".to_owned())
    }

    /// What an escape stands for, read past.
    fn escaped(&mut self) -> Result<char, String> {
        let start = self.at;
        let plain = match self.peek(1) {
            Some(same @ ('"' | '\\' | '/')) => same,
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('u') => {
                let (read, size) = if self.peek(2) == Some('{') {
                    self.braced()
                } else {
                    self.four()
                };
                self.at += size;
                let escape = "Invalid Unicode escape sequence";
                return read.ok_or_else(|| format!("{escape}: \"{}\".", self.since(start)));
            }
            _ => {
                self.at += 2;
                let said = self.since(start);
                return Err(format!("Invalid character escape sequence: \"{said}\"."));
            }
        };
        self.at += 2;
        Ok(plain)
    }

    /// `\u{1F600}`, and how much of the text it is.
    fn braced(&self) -> (Option<char>, usize) {
        let mut point = 0_u32;
        for size in 3..12 {
            match self.peek(size) {
                Some('}') if size > 3 => return (char::from_u32(point), size + 1),
                c => match c.and_then(|c| c.to_digit(16)) {
                    Some(digit) => point = point.saturating_mul(16).saturating_add(digit),
                    None => return (None, size + 1),
                },
            }
        }
        (None, 12)
    }

    fn hex(&self, from: usize) -> Option<u32> {
        (from..from + 4).try_fold(0, |all, at| Some(all * 16 + self.peek(at)?.to_digit(16)?))
    }

    /// `\u00e9`, or two of them for one character, and how much of the text it is.
    fn four(&self) -> (Option<char>, usize) {
        let Some(code) = self.hex(2) else {
            return (None, 6);
        };
        if let Some(c) = char::from_u32(code) {
            return (Some(c), 6);
        }
        let second = (self.peek(6) == Some('\\') && self.peek(7) == Some('u')).then(|| self.hex(8));
        let second = second
            .flatten()
            .filter(|low| (0xdc00..0xe000).contains(low));
        match second.filter(|_| code < 0xdc00) {
            Some(low) => {
                let point = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                (char::from_u32(point), 12)
            }
            None => (None, 6),
        }
    }

    fn block(&mut self) -> Result<Token, String> {
        self.at += 3;
        let mut value = String::new();
        while let Some(c) = self.peek(0) {
            if self.starts("\"\"\"") {
                self.at += 3;
                return Ok(Token {
                    kind: Kind::Block,
                    value,
                });
            }
            if self.starts("\\\"\"\"") {
                value.push_str("\"\"\"");
                self.at += 4;
                continue;
            }
            value.push(c);
            self.at += 1;
        }
        Err("Unterminated string.".to_owned())
    }
}
