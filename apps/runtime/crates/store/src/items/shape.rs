//! How what an item keeps is read (packages/runtime/src/store/threads/itemContent.ts): what each field holds, said as
//! data, so a content keeps the order its writer gave its fields and what a release after this one added to it.

use althar_record::json::Json;

/// What a value is read as.
#[derive(Debug)]
pub(super) enum Shape {
    /// Text.
    Text,
    /// A number.
    Number,
    /// `true` or `false`.
    Flag,
    /// `true` alone.
    Yes,
    /// `null` alone.
    Null,
    /// Anything, read by its own reader.
    Any,
    /// One of these words.
    Words(&'static [&'static str]),
    /// One of these numbers.
    Numbers(&'static [f64]),
    /// The first of these it reads as.
    AnyOf(&'static [Shape]),
    /// A list, whole: one entry that doesn't read, and none of it does.
    List(&'static Shape),
    /// A list without the entries an older release kept of another shape (`Each`).
    Each(&'static Shape),
    /// An object of any names, each value read as this.
    Every(&'static Shape),
    /// An object of these fields alone: any other is left out.
    Only(&'static [Field]),
    /// An object of these fields, first and in this order, and whatever else it holds as it stands (`Kept`).
    Kept(&'static [Field]),
}

/// A field of an object.
#[derive(Debug)]
pub(super) struct Field {
    pub(super) name: &'static str,
    pub(super) shape: Shape,
    pub(super) given: Given,
}

/// What an object is without a field, or with one of another shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Given {
    /// It doesn't read without it.
    Must,
    /// It reads without it, and not with another shape of it.
    Maybe,
    /// It reads without it, and one of another shape as if it weren't there (`kept`).
    Kept,
}

pub(super) const fn must(name: &'static str, shape: Shape) -> Field {
    let given = Given::Must;
    Field { name, shape, given }
}

pub(super) const fn maybe(name: &'static str, shape: Shape) -> Field {
    let given = Given::Maybe;
    Field { name, shape, given }
}

pub(super) const fn kept(name: &'static str, shape: Shape) -> Field {
    let given = Given::Kept;
    Field { name, shape, given }
}

/// A value as its shape reads it; none for one of another shape.
pub(super) fn read(shape: &Shape, value: &Json) -> Option<Json> {
    let as_it_is = |reads: bool| reads.then(|| value.clone());
    match (shape, value) {
        (Shape::Any, _)
        | (Shape::Text, Json::Text(_))
        | (Shape::Number, Json::Number(_))
        | (Shape::Flag, Json::Bool(_))
        | (Shape::Yes, Json::Bool(true))
        | (Shape::Null, Json::Null) => Some(value.clone()),
        (Shape::Words(words), Json::Text(text)) => as_it_is(words.contains(&text.as_str())),
        (Shape::Numbers(numbers), Json::Number(number)) => as_it_is(numbers.contains(number)),
        (Shape::AnyOf(shapes), _) => shapes.iter().find_map(|shape| read(shape, value)),
        (Shape::List(entry), Json::List(entries)) => {
            let read = entries.iter().map(|one| read(entry, one));
            read.collect::<Option<Vec<_>>>().map(Json::List)
        }
        (Shape::Each(entry), Json::List(entries)) => {
            let read = entries.iter().filter_map(|one| read(entry, one));
            Some(Json::List(read.collect()))
        }
        (Shape::Every(each), Json::Fields(given)) => {
            let read = (given.iter()).map(|(name, one)| Some((name.clone(), read(each, one)?)));
            read.collect::<Option<Vec<_>>>().map(Json::Fields)
        }
        (Shape::Only(fields), Json::Fields(_)) => fields_of(fields, value).map(Json::Fields),
        (Shape::Kept(fields), Json::Fields(given)) => {
            with_the_rest(fields, value, given).map(Json::Fields)
        }
        _ => None,
    }
}

/// An object's named fields as they read, in their own order, with whatever else it holds after them; none where one it
/// must have doesn't read.
pub(super) fn with_the_rest(
    fields: &[Field],
    value: &Json,
    given: &[(String, Json)],
) -> Option<Vec<(String, Json)>> {
    let mut read = fields_of(fields, value)?;
    let unnamed = |(name, _): &&(String, Json)| fields.iter().all(|field| field.name != name);
    read.extend(given.iter().filter(unnamed).cloned());
    Some(read)
}

fn fields_of(fields: &[Field], value: &Json) -> Option<Vec<(String, Json)>> {
    let mut all = Vec::new();
    for field in fields {
        let Some(one) = value.get(field.name) else {
            if field.given == Given::Must {
                return None;
            }
            continue;
        };
        match read(&field.shape, one) {
            Some(one) => all.push((field.name.to_owned(), one)),
            None if field.given == Given::Kept => {}
            None => return None,
        }
    }
    Some(all)
}

/// Whether one of the fields has this name, known as the program is built.
pub(super) const fn names(fields: &[Field], name: &str) -> bool {
    let mut at = 0;
    while at < fields.len() {
        if same(fields[at].name.as_bytes(), name.as_bytes()) {
            return true;
        }
        at += 1;
    }
    false
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}
