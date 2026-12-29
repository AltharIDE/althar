//! Where each part of a file of JSON with comments is in its text: as much as an edit in place needs of it.

use super::scanner::{Kind, Scanner, Token};

/// A field of an object: from its name to its value's end.
#[derive(Debug)]
pub(super) struct Field {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub value: Node,
}

/// What a value is.
#[derive(Debug)]
pub(super) enum What {
    Object(Vec<Field>),
    /// Anything else, by JavaScript's name for it.
    Other(&'static str),
}

/// A value, by where it is in the text.
#[derive(Debug)]
pub(super) struct Node {
    pub from: usize,
    pub to: usize,
    pub what: What,
}

impl Node {
    /// The value of an object's field: the first of a name, as `jsonc-parser` finds it.
    pub fn field(&self, name: &str) -> Option<&Node> {
        let What::Object(fields) = &self.what else {
            return None;
        };
        let field = fields.iter().find(|field| field.name == name)?;
        Some(&field.value)
    }
}

struct Reader<'a> {
    text: &'a str,
    scanner: Scanner<'a>,
    next: Token,
}

fn after_trivia(scanner: &mut Scanner) -> Token {
    loop {
        let token = scanner.next();
        match token.kind {
            Kind::Space | Kind::LineBreak | Kind::LineComment | Kind::BlockComment => {}
            _ => return token,
        }
    }
}

/// Where the comma after a place in a text ends, if one is next.
pub(super) fn comma_after(text: &str, at: usize) -> Option<usize> {
    let next = after_trivia(&mut Scanner::new(text.get(at..)?));
    (next.kind == Kind::Comma).then_some(at + next.to)
}

/// How deep a value may be within others: what `serde_json` reads, so nothing deeper is met.
const DEEPEST: usize = 128;

impl Reader<'_> {
    fn take(&mut self) -> Token {
        std::mem::replace(&mut self.next, after_trivia(&mut self.scanner))
    }

    fn take_if(&mut self, kind: Kind) -> Option<Token> {
        (self.next.kind == kind).then(|| self.take())
    }

    fn value(&mut self, deep: usize) -> Option<Node> {
        if deep > DEEPEST {
            return None;
        }
        let first = self.take();
        let text = self.text.get(first.from..first.to)?;
        let (to, what) = match first.kind {
            Kind::OpenBrace => {
                let mut fields = Vec::new();
                loop {
                    if let Some(end) = self.take_if(Kind::CloseBrace) {
                        break (end.to, What::Object(fields));
                    }
                    let name = self.take_if(Kind::Text)?;
                    let said = crate::json::parse(self.text.get(name.from..name.to)?).ok()?;
                    self.take_if(Kind::Colon)?;
                    let value = self.value(deep + 1)?;
                    fields.push(Field {
                        name: said.as_str()?.to_owned(),
                        from: name.from,
                        to: value.to,
                        value,
                    });
                    if self.take_if(Kind::Comma).is_none() && self.next.kind != Kind::CloseBrace {
                        return None;
                    }
                }
            }
            Kind::OpenBracket => loop {
                if let Some(end) = self.take_if(Kind::CloseBracket) {
                    break (end.to, What::Other("array"));
                }
                self.value(deep + 1)?;
                if self.take_if(Kind::Comma).is_none() && self.next.kind != Kind::CloseBracket {
                    return None;
                }
            },
            Kind::Text => (first.to, What::Other("string")),
            Kind::Plain => {
                let what = match text {
                    "null" => "null",
                    "true" | "false" => "boolean",
                    _ => "number",
                };
                (first.to, What::Other(what))
            }
            _ => return None,
        };
        Some(Node {
            from: first.from,
            to,
            what,
        })
    }
}

/// The text's one value; none where it isn't JSON, its comments and a comma before a closing bracket or brace apart.
pub(super) fn read(text: &str) -> Option<Node> {
    let mut scanner = Scanner::new(text);
    let next = after_trivia(&mut scanner);
    let mut reader = Reader {
        text,
        scanner,
        next,
    };
    let root = reader.value(0)?;
    (reader.next.kind == Kind::End).then_some(root)
}
