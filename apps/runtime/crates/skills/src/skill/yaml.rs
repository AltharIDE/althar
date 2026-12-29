//! The YAML of a `SKILL.md`'s front matter, read as `js-yaml`'s `load` reads it: YAML 1.2's own values, with dates and
//! merged keys beside them. The text is read by `saphyr-parser`; what each value is, and which texts are refused, is
//! decided here, as `js-yaml` decides it.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use althar_kit::js::Pattern;
use saphyr_parser::{Event, Parser, ScalarStyle, StrInput, Tag};

/// A value of a YAML text, of the kinds a skill's fields are told apart by.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    /// A date, as it is written.
    Date(String),
    List(Rc<Vec<Self>>),
    /// A mapping's keys, each once, as JavaScript goes through an object's: whole numbers first, then in order.
    Map(Rc<Vec<(String, Self)>>),
}

impl Value {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// How deep a text's values may go, as `js-yaml` has it.
const DEEPEST: usize = 100;

/// How deep they may go with what their aliases stand for, which `js-yaml` doesn't count.
const DEEPEST_IN_ALL: usize = 1000;

/// How many keys a text may merge, and how many mappings at once.
const MOST_MERGED: usize = 10_000;
const MOST_AT_ONCE: usize = 100;

/// The one document a text holds: none where it doesn't read, or holds more than one.
pub fn load(text: &str) -> Option<Value> {
    // Refused wherever they are: in a quoted text `js-yaml` refuses them too, and one escaped is told from them only here.
    if text.contains(|c: char| c < ' ' && !matches!(c, '\t' | '\n' | '\r')) {
        return None;
    }
    let mut reading = Reading {
        events: Parser::new_from_str(text),
        anchors: HashMap::new(),
        merged: 0,
    };
    let mut document = None;
    loop {
        match reading.next()? {
            Event::StreamStart | Event::DocumentEnd | Event::Nothing => {}
            Event::DocumentStart(_) if document.is_none() => {
                let first = reading.next()?;
                document = Some(reading.value(first, 1)?.0);
            }
            Event::StreamEnd => return Some(document.unwrap_or(Value::Null)),
            _ => return None,
        }
    }
}

/// A value, and how many levels of values it has.
type Read = (Value, usize);

struct Reading<'a> {
    events: Parser<'a, StrInput<'a>>,
    anchors: HashMap<usize, Read>,
    merged: usize,
}

impl<'a> Reading<'a> {
    fn next(&mut self) -> Option<Event<'a>> {
        self.events.next_event()?.ok().map(|(event, _)| event)
    }

    fn value(&mut self, event: Event<'a>, level: usize) -> Option<Read> {
        if level > DEEPEST {
            return None;
        }
        let (anchor, read) = match event {
            Event::Alias(anchor) => {
                let read = self.anchors.get(&anchor)?.clone();
                return (level + read.1 <= DEEPEST_IN_ALL).then_some(read);
            }
            Event::Scalar(text, style, anchor, tag) => {
                let plain = style == ScalarStyle::Plain;
                let quoted = matches!(style, ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted);
                if !quoted && text.chars().any(is_unprintable) {
                    return None;
                }
                (anchor, (scalar(&text, plain, tag.as_deref())?, 1))
            }
            Event::SequenceStart(anchor, tag) => {
                let kept = ["seq", "omap", "pairs"];
                tag.is_none_or(|tag| kind_of(&tag).is_none_or(|kind| kept.contains(&kind)))
                    .then_some(())?;
                (anchor, self.list(level)?)
            }
            Event::MappingStart(anchor, tag) => {
                let kept = ["map", "set"];
                tag.is_none_or(|tag| kind_of(&tag).is_none_or(|kind| kept.contains(&kind)))
                    .then_some(())?;
                (anchor, self.mapping(level)?)
            }
            _ => return None,
        };
        if anchor != 0 {
            self.anchors.insert(anchor, read.clone());
        }
        Some(read)
    }

    fn list(&mut self, level: usize) -> Option<Read> {
        let (mut all, mut deepest) = (Vec::new(), 0);
        loop {
            match self.next()? {
                Event::SequenceEnd => return Some((Value::List(Rc::new(all)), deepest + 1)),
                event => {
                    let (value, deep) = self.value(event, level + 1)?;
                    deepest = deepest.max(deep);
                    all.push(value);
                }
            }
        }
    }

    fn mapping(&mut self, level: usize) -> Option<Read> {
        let (mut kept, mut deepest) = (Mapping::default(), 0);
        loop {
            let event = self.next()?;
            if matches!(event, Event::MappingEnd) {
                return Some((Value::Map(Rc::new(kept.done())), deepest + 1));
            }
            let merges =
                matches!(&event, Event::Scalar(text, ScalarStyle::Plain, _, None) if text == "<<");
            let (key, _) = self.value(event, level + 1)?;
            let event = self.next()?;
            let (value, deep) = self.value(event, level + 1)?;
            deepest = deepest.max(deep);
            if merges {
                self.merge(&mut kept, &value)?;
            } else {
                kept.keep(key_of(&key)?, value)?;
            }
        }
    }

    /// Takes in what a `<<` names: a mapping, or a list of them, whose keys give way to the mapping's own.
    fn merge(&mut self, into: &mut Mapping, value: &Value) -> Option<()> {
        let one = std::slice::from_ref(value);
        let all = match value {
            Value::List(all) if all.len() > MOST_AT_ONCE => return None,
            Value::List(all) => all.as_slice(),
            _ => one,
        };
        for each in all {
            self.merged += 1;
            let fields: Vec<(String, Value)> = match each {
                Value::Map(fields) => fields.to_vec(),
                Value::List(all) => (0..)
                    .map(|at: usize| at.to_string())
                    .zip(all.iter().cloned())
                    .collect(),
                Value::Date(_) => Vec::new(),
                _ => return None,
            };
            self.merged += fields.len();
            if self.merged > MOST_MERGED {
                return None;
            }
            for (key, value) in fields {
                into.lend(key, value);
            }
        }
        Some(())
    }
}

/// A mapping as it is read.
#[derive(Default)]
struct Mapping {
    fields: Vec<(String, Value)>,
    /// Where each key is, and whether it was merged in, so one of the mapping's own may take its place.
    places: HashMap<String, (usize, bool)>,
}

impl Mapping {
    /// Keeps a field of the mapping's own: none for a key it has already.
    fn keep(&mut self, key: String, value: Value) -> Option<()> {
        match self.places.get_mut(&key) {
            Some((_, false)) => return None,
            Some((at, lent)) => {
                *lent = false;
                self.fields.get_mut(*at)?.1 = value;
            }
            None => {
                self.places.insert(key.clone(), (self.fields.len(), false));
                self.fields.push((key, value));
            }
        }
        Some(())
    }

    /// Keeps a field merged in, where the mapping has none by that key.
    fn lend(&mut self, key: String, value: Value) {
        if !self.places.contains_key(&key) {
            self.places.insert(key.clone(), (self.fields.len(), true));
            self.fields.push((key, value));
        }
    }

    fn done(self) -> Vec<(String, Value)> {
        let (mut places, names): (Vec<_>, Vec<_>) = self
            .fields
            .into_iter()
            .partition(|(key, _)| super::files::place(key).is_some());
        places.sort_by_key(|(key, _)| super::files::place(key));
        places.extend(names);
        places
    }
}

/// What a key is as text, as JavaScript writes it: none for a list with a list in it, which `js-yaml` refuses.
fn key_of(key: &Value) -> Option<String> {
    const OBJECT: &str = "[object Object]";
    let written = |value: &Value| match value {
        Value::Null => "null".to_owned(),
        Value::Bool(is) => is.to_string(),
        Value::Number(number) => ryu_js::Buffer::new().format(*number).to_owned(),
        Value::Text(text) | Value::Date(text) => text.clone(),
        Value::List(_) | Value::Map(_) => OBJECT.to_owned(),
    };
    let Value::List(all) = key else {
        return Some(written(key));
    };
    let each = |value: &Value| match value {
        Value::List(_) => None,
        Value::Null => Some(String::new()),
        value => Some(written(value)),
    };
    let all: Option<Vec<String>> = all.iter().map(each).collect();
    all.map(|all| all.join(","))
}

/// What YAML's own kind a tag names: none for `!`, which leaves a value as it is.
fn kind_of(tag: &Tag) -> Option<&str> {
    match (tag.handle.as_str(), tag.suffix.as_str()) {
        ("", "!") => None,
        ("tag:yaml.org,2002:", kind) => Some(kind),
        ("", whole) => Some(whole.strip_prefix("tag:yaml.org,2002:").unwrap_or("")),
        _ => Some(""),
    }
}

/// A text of the document: what it reads as where it is written plainly with no tag, or what its tag makes of it.
fn scalar(text: &str, plain: bool, tag: Option<&Tag>) -> Option<Value> {
    let nothing = plain && text.is_empty();
    let as_text = || Value::Text(text.to_owned());
    let Some(tag) = tag else {
        return Some(match plain {
            true => plainly(text),
            false => as_text(),
        });
    };
    match kind_of(tag) {
        None if nothing => Some(Value::Null),
        None => Some(as_text()),
        Some("str") => Some(as_text()),
        Some("null") if nothing || (!text.is_empty() && is_null(text)) => Some(Value::Null),
        Some("bool") => bool_in(text).map(Value::Bool),
        Some("int") => whole_in(text).map(Value::Number),
        Some("float") => number_in(text).map(Value::Number),
        Some("timestamp") if is_date(text) => Some(Value::Date(text.to_owned())),
        // Its bytes, by their places: nothing a skill says is any, so none is read.
        Some("binary") if !nothing && is_binary(text) => Some(Value::Map(Rc::new(vec![(
            "0".to_owned(),
            Value::Number(0.0),
        )]))),
        Some("seq" | "omap" | "pairs") if nothing => Some(Value::List(Rc::default())),
        Some("map" | "set") if nothing => Some(Value::Map(Rc::default())),
        _ => None,
    }
}

fn plainly(text: &str) -> Value {
    if is_null(text) {
        return Value::Null;
    }
    if let Some(is) = bool_in(text) {
        return Value::Bool(is);
    }
    if let Some(number) = whole_in(text).or_else(|| number_in(text)) {
        return Value::Number(number);
    }
    match is_date(text) {
        true => Value::Date(text.to_owned()),
        false => Value::Text(text.to_owned()),
    }
}

fn is_null(text: &str) -> bool {
    matches!(text, "" | "~" | "null" | "Null" | "NULL")
}

fn bool_in(text: &str) -> Option<bool> {
    match text {
        "true" | "True" | "TRUE" => Some(true),
        "false" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

/// A whole number, in any of the bases YAML writes one in.
fn whole_in(text: &str) -> Option<f64> {
    let (sign, digits) = match text.as_bytes().first()? {
        b'-' => (-1.0, text.get(1..)?),
        b'+' => (1.0, text.get(1..)?),
        _ => (1.0, text),
    };
    let based = [("0b", 2), ("0o", 8), ("0x", 16)];
    let based = based.iter().find_map(|(mark, base)| {
        let digits = digits.strip_prefix(mark)?;
        Some((digits, *base))
    });
    let (digits, base) = based.unwrap_or((digits, 10));
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(base)) {
        return None;
    }
    let number = match base {
        10 => digits.parse().ok()?,
        _ => digits.chars().fold(0.0, |sum, digit| {
            sum * f64::from(base) + f64::from(digit.to_digit(base).unwrap_or_default())
        }),
    };
    number.is_finite().then_some(sign * number)
}

fn number_in(text: &str) -> Option<f64> {
    static NUMBER: LazyLock<Pattern> = LazyLock::new(|| {
        Pattern::new(
            r"^(?:[-+]?(?:[0-9]+)(?:\.[0-9]*)?(?:[eE][-+]?[0-9]+)?|\.[0-9]+(?:[eE][-+]?[0-9]+)?)$",
        )
    });
    match text {
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return Some(f64::INFINITY),
        "-.inf" | "-.Inf" | "-.INF" => return Some(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return Some(f64::NAN),
        _ => {}
    }
    let number: f64 = NUMBER.test(text).then(|| text.parse().ok())??;
    number.is_finite().then_some(number)
}

fn is_binary(text: &str) -> bool {
    let of = |c: &char| !matches!(c, '\r' | '\n');
    let taken = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    text.chars().filter(of).all(taken) && text.chars().filter(of).count() % 4 == 0
}

fn is_date(text: &str) -> bool {
    static DATE: LazyLock<Pattern> =
        LazyLock::new(|| Pattern::new(r"^([0-9][0-9][0-9][0-9])-([0-9][0-9])-([0-9][0-9])$"));
    static TIME: LazyLock<Pattern> = LazyLock::new(|| {
        Pattern::new(
            r"^([0-9][0-9][0-9][0-9])-([0-9][0-9]?)-([0-9][0-9]?)(?:[Tt]|[ \t]+)([0-9][0-9]?):([0-9][0-9]):([0-9][0-9])(?:\.([0-9]*))?(?:[ \t]*(Z|([-+])([0-9][0-9]?)(?::([0-9][0-9]))?))?$",
        )
    });
    DATE.test(text) || TIME.test(text)
}

/// What `js-yaml` refuses in a text that isn't quoted.
fn is_unprintable(c: char) -> bool {
    matches!(c, '\0'..='\u{8}' | '\u{B}' | '\u{C}' | '\u{E}'..='\u{1F}' | '\u{7F}'..='\u{84}' | '\u{86}'..='\u{9F}' | '\u{FFFE}' | '\u{FFFF}')
}
