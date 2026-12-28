//! A GraphQL query read before it is sent: what it does, and every field it asks for. What is read is what GraphQL's executable
//! documents hold; what isn't is refused in graphql-js's words, as the TypeScript refuses it.

use super::lexer::{Kind, Lexer, Token};

/// How many tokens a query has at most.
const TOKENS: usize = 10_000;

/// How deep a query goes at most, each selection, list or object in another: far past any that is written, and short of what
/// would run this thread out of its stack.
const DEEP: usize = 200;

/// What an operation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    Query,
    Mutation,
    Subscription,
}

/// What a document asks.
#[derive(Debug, Default)]
pub(super) struct Document {
    /// Each operation, and whether it asks for one field alone.
    pub(super) operations: Vec<(Operation, bool)>,
    /// Every field's own name, whatever it is called by, as they are written, fragments' too.
    pub(super) fields: Vec<String>,
}

/// Reads a document, or says why it can't be.
pub(super) fn parse(text: &str) -> Result<Document, String> {
    let mut parser = Parser {
        lexer: Lexer::new(text),
        token: Token {
            kind: Kind::End,
            value: String::new(),
        },
        read: 0,
        deep: 0,
        document: Document::default(),
    };
    let done = parser.document();
    done.map_err(|why| format!("Syntax Error: {why}"))?;
    Ok(parser.document)
}

type Read<T = ()> = Result<T, String>;

struct Parser {
    lexer: Lexer,
    /// The token it stands at.
    token: Token,
    read: usize,
    deep: usize,
    document: Document,
}

impl Parser {
    fn advance(&mut self) -> Read<Token> {
        let next = self.lexer.next()?;
        if next.kind != Kind::End {
            self.read += 1;
            if self.read > TOKENS {
                return Err(format!(
                    "Document contains more that {TOKENS} tokens. Parsing aborted."
                ));
            }
        }
        Ok(std::mem::replace(&mut self.token, next))
    }

    fn at(&self, mark: &'static str) -> bool {
        self.token.kind == Kind::Mark(mark)
    }

    fn at_word(&self, word: &str) -> bool {
        self.token.kind == Kind::Name && self.token.value == word
    }

    fn unexpected<T>(&self) -> Read<T> {
        Err(format!("Unexpected {}.", self.token.named()))
    }

    fn found<T>(&self, wanted: &str) -> Read<T> {
        Err(format!("Expected {wanted}, found {}.", self.token.named()))
    }

    fn expect(&mut self, mark: &'static str) -> Read {
        if !self.at(mark) {
            return self.found(&format!("\"{mark}\""));
        }
        self.advance().map(drop)
    }

    /// Past a mark, where it is there.
    fn past(&mut self, mark: &'static str) -> Read<bool> {
        let there = self.at(mark);
        if there {
            self.advance()?;
        }
        Ok(there)
    }

    fn name(&mut self) -> Read<String> {
        if self.token.kind != Kind::Name {
            return self.found("Name");
        }
        Ok(self.advance()?.value)
    }

    /// Something in another of its kind, no deeper than it goes.
    fn within(&mut self, read: impl FnOnce(&mut Self) -> Read) -> Read {
        self.deep += 1;
        if self.deep > DEEP {
            return Err("Document is nested too deep. Parsing aborted.".to_owned());
        }
        read(self)?;
        self.deep -= 1;
        Ok(())
    }

    /// Each of what stands between two marks, one at least.
    fn many(
        &mut self,
        open: &'static str,
        close: &'static str,
        mut one: impl FnMut(&mut Self) -> Read,
    ) -> Read<usize> {
        self.expect(open)?;
        let mut count = 0;
        loop {
            one(self)?;
            count += 1;
            if self.past(close)? {
                return Ok(count);
            }
        }
    }

    fn document(&mut self) -> Read {
        self.advance()?;
        loop {
            self.definition()?;
            if self.token.kind == Kind::End {
                return Ok(());
            }
        }
    }

    fn definition(&mut self) -> Read {
        if self.at("{") {
            return self.operation(Operation::Query);
        }
        if matches!(self.token.kind, Kind::Text | Kind::Block) {
            // One before what a service's schema holds, which is none of what a call sends.
            self.advance()?;
            return if self.token.kind == Kind::Name {
                Err(
                    "Unexpected description, descriptions are supported only on type definitions."
                        .to_owned(),
                )
            } else {
                self.unexpected()
            };
        }
        let operation = match self.token.value.as_str() {
            _ if self.token.kind != Kind::Name => return self.unexpected(),
            "query" => Operation::Query,
            "mutation" => Operation::Mutation,
            "subscription" => Operation::Subscription,
            "fragment" => return self.fragment(),
            _ => return self.unexpected(),
        };
        self.advance()?;
        if self.token.kind == Kind::Name {
            self.advance()?;
        }
        if self.at("(") {
            self.many("(", ")", Self::variable)?;
        }
        self.directives(false)?;
        self.operation(operation)
    }

    fn operation(&mut self, operation: Operation) -> Read {
        // Its one selection is a field, or a fragment, which can hold many.
        let mut fields = 0;
        let count = self.many("{", "}", |parser| {
            fields += usize::from(!parser.at("..."));
            parser.selection()
        })?;
        let alone = count == 1 && fields == 1;
        self.document.operations.push((operation, alone));
        Ok(())
    }

    fn fragment(&mut self) -> Read {
        self.advance()?;
        if self.at_word("on") {
            return self.unexpected();
        }
        self.name()?;
        if !self.at_word("on") {
            return self.found("\"on\"");
        }
        self.advance()?;
        self.name()?;
        self.directives(false)?;
        self.selections()
    }

    fn selections(&mut self) -> Read {
        self.within(|parser| parser.many("{", "}", Self::selection).map(drop))
    }

    fn selection(&mut self) -> Read {
        if self.past("...")? {
            let on = self.at_word("on");
            if !on && self.token.kind == Kind::Name {
                self.advance()?;
                return self.directives(false);
            }
            if on {
                self.advance()?;
                self.name()?;
            }
            self.directives(false)?;
            return self.selections();
        }
        let mut name = self.name()?;
        if self.past(":")? {
            name = self.name()?;
        }
        self.document.fields.push(name);
        self.arguments(false)?;
        self.directives(false)?;
        if self.at("{") {
            self.selections()?;
        }
        Ok(())
    }

    fn variable(&mut self) -> Read {
        self.expect("$")?;
        self.name()?;
        self.expect(":")?;
        self.kind()?;
        if self.past("=")? {
            self.value(true)?;
        }
        self.directives(true)
    }

    /// A variable's type.
    fn kind(&mut self) -> Read {
        if self.past("[")? {
            self.within(Self::kind)?;
            self.expect("]")?;
        } else {
            self.name()?;
        }
        self.past("!").map(drop)
    }

    fn arguments(&mut self, constant: bool) -> Read {
        if self.at("(") {
            self.many("(", ")", |parser| parser.named_value(constant))?;
        }
        Ok(())
    }

    fn named_value(&mut self, constant: bool) -> Read {
        self.name()?;
        self.expect(":")?;
        self.value(constant)
    }

    fn directives(&mut self, constant: bool) -> Read {
        while self.past("@")? {
            self.name()?;
            self.arguments(constant)?;
        }
        Ok(())
    }

    /// A value: a constant one names no variable.
    fn value(&mut self, constant: bool) -> Read {
        match self.token.kind {
            Kind::Mark("[") => self.within(|parser| {
                parser.advance()?;
                while !parser.past("]")? {
                    parser.value(constant)?;
                }
                Ok(())
            }),
            Kind::Mark("{") => self.within(|parser| {
                parser.advance()?;
                while !parser.past("}")? {
                    parser.named_value(constant)?;
                }
                Ok(())
            }),
            Kind::Mark("$") => {
                self.advance()?;
                if !constant {
                    return self.name().map(drop);
                }
                Err(if self.token.kind == Kind::Name {
                    let name = &self.token.value;
                    format!("Unexpected variable \"${name}\" in constant value.")
                } else {
                    "Unexpected \"$\".".to_owned()
                })
            }
            Kind::Mark(_) | Kind::End => self.unexpected(),
            _ => self.advance().map(drop),
        }
    }
}
