//! What a tool's input is read as: its Effect Schema as data, from tools.json (packages/runtime/tests/support/toolTakes.ts
//! writes it), and the reading of an input by it, in Effect's order and words. The input schema the agent is listed isn't
//! enough for that: a tool lists limits its reading doesn't hold to, and holds to some it doesn't list.

mod pattern;
mod read;
mod script_pattern;
mod union;

use serde::Deserialize;

pub use pattern::Pattern;
pub use read::{Issue, Issues, Step};
pub use script_pattern::reads as reads_as_pattern;

/// What a value is read as, and what it has to hold to then.
#[derive(Debug, Deserialize)]
pub struct Takes {
    #[serde(flatten)]
    kind: Kind,
    #[serde(default)]
    checks: Vec<Check>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Kind {
    String,
    Number,
    Boolean,
    Null,
    Undefined,
    /// Anything, as it is.
    Unknown,
    /// One value, read as `read_as` where it is read as another.
    Literal {
        value: Literal,
        #[serde(rename = "as")]
        read_as: Option<Literal>,
    },
    List {
        of: Box<Takes>,
    },
    /// Its fields, in the order they are read; one it doesn't name is dropped, or read as `rest`.
    Object {
        fields: Vec<Field>,
        rest: Option<Box<Takes>>,
    },
    /// The first of these it reads as.
    One {
        of: Vec<Takes>,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
enum Literal {
    String(String),
    Boolean(bool),
    Number(f64),
}

/// A field: its name, what it is read as, and whether it may be left out.
#[derive(Debug, Deserialize)]
#[serde(from = "Written")]
struct Field {
    name: String,
    takes: Takes,
    optional: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Needed((String, Takes)),
    Optional((String, Takes, bool)),
}

impl From<Written> for Field {
    fn from(written: Written) -> Self {
        let (name, takes, optional) = match written {
            Written::Needed((name, takes)) => (name, takes, false),
            Written::Optional(field) => field,
        };
        Self {
            name,
            takes,
            optional,
        }
    }
}

/// A check on a value already read: what it expects, in a refusal's words, and what it looks at.
#[derive(Debug, Deserialize)]
struct Check {
    expected: String,
    #[serde(flatten)]
    looks: Looks,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Looks {
    /// Whether it is a safe integer.
    Integer(bool),
    /// A text at least this long, in UTF-16, or a list of at least as many.
    Least(usize),
    /// A text at most this long, or a list of at most as many.
    Most(usize),
    /// A number no less than the first and no more than the second.
    Between([f64; 2]),
    Pattern(Pattern),
    /// The field named reads as a regular expression, where the object's `match` is `matches`.
    ReadsAsPattern(String),
}

/// How much of what is wrong is said, and whether a field nobody takes is wrong.
#[derive(Clone, Copy, Debug, Default)]
pub struct How {
    /// Every issue, rather than the first.
    pub all: bool,
    /// A field an object doesn't take is an issue, rather than dropped.
    pub no_more: bool,
}
