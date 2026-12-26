//! What the contract's schemas make of an object as a client decodes it (`FeedObjects`), so the store keeps what the
//! TypeScript store keeps: each struct only its own fields, what a newer workspace added left out; an open union's
//! member this client doesn't know as its fallback, as null where it is one or none (`KnownOrNull`, a thread's item),
//! or left out of its list (`KnownArray`, a card's calls); and open literals' unknown text as their fallback (a gone
//! object's `of`). The shapes are the schemas', written by apps/native/scripts/storeVectors.ts to shapes.json, which
//! `--check` holds to them; tests/vectors/decoded.json holds this to what the schemas decode.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

/// A shape, as shapes.json says it (its writer says each form).
enum Shape {
    /// The value as sent.
    Any,
    /// A struct of the table, by its index.
    Struct(usize),
    Record(Box<Shape>),
    List(Box<Shape>),
    /// An open union, told apart by `key`.
    Open {
        key: String,
        members: HashMap<String, Shape>,
        fallback: String,
        /// One it doesn't know is null (`KnownOrNull`).
        null: bool,
        /// One it doesn't know is left out of its list (`KnownArray`).
        dropped: bool,
    },
    /// An open union some of whose members a newer workspace may narrow in ways this client doesn't know (when an
    /// automation runs): one whose narrowing, by its tag, doesn't hold reads as the union's fallback, as said without it
    /// it would say more than it does.
    Narrowed {
        union: Box<Shape>,
        by: HashMap<String, Vec<(String, Narrowing)>>,
    },
    Literals {
        said: Vec<Value>,
        fallback: Value,
    },
    /// The first member the value is of: by its JSON kind, and for a struct, the fields it needs and the literals it
    /// says.
    Union(Vec<(char, Shape)>),
}

/// What a field that narrows a member may be, where it is said.
enum Narrowing {
    One(Vec<Value>),
    /// At most so many structs.
    Filters {
        most: usize,
        /// Their fields said as literals, and what each may be.
        fields: Vec<(String, Vec<Value>)>,
        /// The field with what they compare with, and how long it may be, in UTF-16 units.
        words: (String, usize),
        /// The field and the literal by which those words are a pattern.
        pattern: (String, Value),
    },
}

impl Narrowing {
    fn read(value: &Value) -> Narrowing {
        let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let size = |value: &Value| value.as_u64().unwrap_or_default() as usize;
        match value.get("a").and_then(Value::as_object) {
            Some(fields) => Narrowing::Filters {
                most: size(&value["m"]),
                fields: (fields.iter())
                    .map(|(name, said)| (name.clone(), list(said)))
                    .collect(),
                words: (text(&value["s"][0]), size(&value["s"][1])),
                pattern: (text(&value["p"][0]), value["p"][1].clone()),
            },
            None => Narrowing::One(list(&value["l"])),
        }
    }

    /// Whether this client knows what `value` says, as the contract's own checks have it (`EventFilter`).
    fn holds(&self, value: &Value) -> bool {
        match self {
            Narrowing::One(said) => said.contains(value),
            Narrowing::Filters {
                most,
                fields,
                words: (words, longest),
                pattern: (by, pattern),
            } => {
                let filter = |one: &Value| {
                    let known = |(name, said): &(String, Vec<Value>)| {
                        one.get(name).is_some_and(|value| said.contains(value))
                    };
                    let Some(words) = one.get(words).and_then(Value::as_str) else {
                        return false;
                    };
                    fields.iter().all(known)
                        && says_something(words)
                        && words.encode_utf16().count() <= *longest
                        && (one.get(by) != Some(pattern) || is_pattern(words))
                };
                (value.as_array()).is_some_and(|all| all.len() <= *most && all.iter().all(filter))
            }
        }
    }
}

/// Whether anything in it isn't white space, as JavaScript’s `\S` has it.
fn says_something(words: &str) -> bool {
    static SAID: OnceLock<regress::Regex> = OnceLock::new();
    let said = SAID.get_or_init(|| regress::Regex::new(r"\S").expect("a pattern"));
    said.find(words).is_some()
}

/// Whether it reads as one of JavaScript's patterns, in any case.
fn is_pattern(words: &str) -> bool {
    regress::Regex::with_flags(words, "i").is_ok()
}

/// A struct's fields, by name, in order.
struct Fields {
    fields: Vec<(String, Shape)>,
    optional: Vec<String>,
    /// The fields said as literals, and what each may be.
    tags: Vec<(String, Vec<Value>)>,
}

struct Shapes {
    roots: HashMap<String, Shape>,
    table: Vec<Fields>,
}

fn shape_of(value: &Value) -> Shape {
    match value {
        Value::Number(at) => Shape::Struct(at.as_u64().unwrap_or_default() as usize),
        Value::Object(shape) => {
            if let Some(union) = shape.get("w") {
                let narrowings = |fields: &Value| {
                    (fields.as_object().into_iter().flatten())
                        .map(|(name, how)| (name.clone(), Narrowing::read(how)))
                        .collect()
                };
                Shape::Narrowed {
                    union: Box::new(shape_of(union)),
                    by: (shape.get("c").and_then(Value::as_object))
                        .into_iter()
                        .flatten()
                        .map(|(tag, fields)| (tag.clone(), narrowings(fields)))
                        .collect(),
                }
            } else if let Some(each) = shape.get("a") {
                Shape::List(Box::new(shape_of(each)))
            } else if let Some(each) = shape.get("r") {
                Shape::Record(Box::new(shape_of(each)))
            } else if let Some(key) = shape.get("k").and_then(Value::as_str) {
                let members = shape
                    .get("m")
                    .and_then(Value::as_object)
                    .map(|members| {
                        members
                            .iter()
                            .map(|(tag, member)| (tag.clone(), shape_of(member)))
                            .collect()
                    })
                    .unwrap_or_default();
                Shape::Open {
                    key: key.to_owned(),
                    members,
                    fallback: shape
                        .get("f")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_owned(),
                    null: shape.contains_key("n"),
                    dropped: shape.contains_key("d"),
                }
            } else if let Some(said) = shape.get("l").and_then(Value::as_array) {
                Shape::Literals {
                    said: said.clone(),
                    fallback: shape.get("f").cloned().unwrap_or(Value::Null),
                }
            } else if let Some(members) = shape.get("u").and_then(Value::as_array) {
                Shape::Union(
                    members
                        .iter()
                        .map(|member| {
                            let kind = member[0].as_str().and_then(|kind| kind.chars().next());
                            (kind.unwrap_or('*'), shape_of(&member[1]))
                        })
                        .collect(),
                )
            } else {
                Shape::Any
            }
        }
        _ => Shape::Any,
    }
}

fn fields_of(value: &Value) -> Fields {
    let names = |field: &str| -> Vec<String> {
        value
            .get(field)
            .and_then(Value::as_array)
            .map(|names| {
                names
                    .iter()
                    .filter_map(|name| name.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    Fields {
        fields: value
            .get("o")
            .and_then(Value::as_object)
            .map(|fields| {
                fields
                    .iter()
                    .map(|(name, shape)| (name.clone(), shape_of(shape)))
                    .collect()
            })
            .unwrap_or_default(),
        optional: names("q"),
        tags: value
            .get("t")
            .and_then(Value::as_object)
            .map(|tags| {
                tags.iter()
                    .map(|(name, said)| {
                        (name.clone(), said.as_array().cloned().unwrap_or_default())
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn shapes() -> &'static Shapes {
    static SHAPES: OnceLock<Shapes> = OnceLock::new();
    SHAPES.get_or_init(|| {
        let written: Value =
            serde_json::from_str(include_str!("shapes.json")).expect("shapes.json is JSON");
        Shapes {
            roots: written["roots"]
                .as_object()
                .map(|roots| {
                    roots
                        .iter()
                        .map(|(kind, shape)| (kind.clone(), shape_of(shape)))
                        .collect()
                })
                .unwrap_or_default(),
            table: written["table"]
                .as_array()
                .map(|table| table.iter().map(fields_of).collect())
                .unwrap_or_default(),
        }
    })
}

/// What a value decodes as: itself, as its shape makes it; nothing, where its list leaves it out; or undefined, which
/// the wire sends as null where a field may be left out, and which leaves it out.
enum Decoded {
    Value(Value),
    Left,
    Undefined,
}

impl Decoded {
    fn or_null(self) -> Value {
        match self {
            Decoded::Value(value) => value,
            Decoded::Left | Decoded::Undefined => Value::Null,
        }
    }
}

/// Whether a value is of a union's member: its JSON kind, and for a struct, every field it needs there and each it says
/// as a literal one it may be.
fn is_of(shapes: &Shapes, kind: char, shape: &Shape, value: &Value) -> bool {
    match (kind, value) {
        ('*', _) => true,
        ('o', Value::Object(fields)) => match shape {
            Shape::Struct(at) => shapes.table.get(*at).is_none_or(|struct_| {
                struct_.fields.iter().all(|(name, _)| {
                    fields.contains_key(name) || struct_.optional.iter().any(|one| one == name)
                }) && struct_
                    .tags
                    .iter()
                    .all(|(name, said)| fields.get(name).is_none_or(|value| said.contains(value)))
            }),
            _ => true,
        },
        ('a', Value::Array(_)) | ('s', Value::String(_)) | ('n', Value::Number(_)) => true,
        // Undefined crosses the wire as null.
        ('b', Value::Bool(_)) | ('z' | 'v', Value::Null) => true,
        _ => false,
    }
}

fn decode(shapes: &Shapes, shape: &Shape, value: Value) -> Decoded {
    match shape {
        Shape::Any => Decoded::Value(value),
        Shape::Struct(at) => match (shapes.table.get(*at), value) {
            (Some(struct_), Value::Object(mut sent)) => {
                let mut kept = Map::new();
                for (name, field) in &struct_.fields {
                    let Some(one) = sent.remove(name) else {
                        continue;
                    };
                    match decode(shapes, field, one) {
                        Decoded::Undefined => {}
                        one => {
                            kept.insert(name.clone(), one.or_null());
                        }
                    }
                }
                Decoded::Value(Value::Object(kept))
            }
            (_, other) => Decoded::Value(other),
        },
        Shape::Record(each) => match value {
            Value::Object(sent) => Decoded::Value(Value::Object(
                sent.into_iter()
                    .map(|(name, one)| (name, decode(shapes, each, one).or_null()))
                    .collect(),
            )),
            other => Decoded::Value(other),
        },
        Shape::List(each) => match value {
            Value::Array(sent) => Decoded::Value(Value::Array(
                sent.into_iter()
                    .filter_map(|one| match decode(shapes, each, one) {
                        Decoded::Left => None,
                        one => Some(one.or_null()),
                    })
                    .collect(),
            )),
            other => Decoded::Value(other),
        },
        Shape::Open {
            key,
            members,
            fallback,
            null,
            dropped,
        } => {
            let member = value
                .get(key)
                .and_then(Value::as_str)
                .and_then(|tag| members.get(tag));
            match member {
                Some(member) => decode(shapes, member, value),
                None if *null => Decoded::Value(Value::Null),
                None if *dropped => Decoded::Left,
                None => Decoded::Value(Value::Object(Map::from_iter([(
                    key.clone(),
                    Value::String(fallback.clone()),
                )]))),
            }
        }
        Shape::Narrowed { union, by } => {
            let Shape::Open { key, fallback, .. } = &**union else {
                return decode(shapes, union, value);
            };
            let tag = value.get(key).and_then(Value::as_str);
            let known = tag.and_then(|tag| by.get(tag)).is_none_or(|fields| {
                fields.iter().all(|(name, how)| {
                    // Undefined crosses the wire as null: it isn't narrowed by it.
                    (value.get(name).filter(|said| !said.is_null()))
                        .is_none_or(|said| how.holds(said))
                })
            });
            match known {
                true => decode(shapes, union, value),
                false => Decoded::Value(json!({ (key): fallback })),
            }
        }
        Shape::Literals { said, fallback } => match value {
            Value::String(_) if !said.contains(&value) => Decoded::Value(fallback.clone()),
            other => Decoded::Value(other),
        },
        Shape::Union(members) => {
            match members
                .iter()
                .find(|(kind, member)| is_of(shapes, *kind, member, &value))
            {
                Some(('v', _)) => Decoded::Undefined,
                Some((_, member)) => decode(shapes, member, value),
                None => Decoded::Value(value),
            }
        }
    }
}

/// An object of a kind the store keeps, or gone, as the contract's schemas decode it.
pub(crate) fn decoded(kind: &str, value: Value) -> Value {
    let shapes = shapes();
    match shapes.roots.get(kind) {
        Some(shape) => decode(shapes, shape, value).or_null(),
        None => value,
    }
}

/// Text a newer workspace may say where these are known: another reads as `fallback`.
pub(crate) fn open_literal(said: String, known: &[&str], fallback: &str) -> String {
    if known.contains(&said.as_str()) {
        said
    } else {
        fallback.to_owned()
    }
}
