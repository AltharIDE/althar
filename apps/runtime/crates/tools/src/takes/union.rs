//! Which of several a value may be read as, before any reads it (`getCandidateIndex`, SchemaAST.ts): those of its type,
//! and, among objects told apart by a field of one value, those the field names. A refusal says what those that may be it
//! found, or, where none may, all it could have been.

use std::collections::BTreeSet;

use althar_rules::json::Json;

use super::{Kind, Literal, Takes};

/// The places in `of`, in order, of what `input` may be read as.
pub(super) fn candidates(of: &[Takes], input: &Json) -> Vec<usize> {
    let alone = |takes: &Takes| matches!(takes.kind, Kind::Literal { .. });
    if !of.is_empty() && of.iter().all(alone) {
        return (0..of.len())
            .filter(|at| is_literal(of, *at, input))
            .collect();
    }
    let told: Vec<Vec<Told<'_>>> = of.iter().map(told_by).collect();
    // Those nothing tells apart but their type.
    let by_type = || -> BTreeSet<usize> {
        (0..of.len())
            .filter(|at| told.get(*at).is_some_and(Vec::is_empty))
            .filter(|at| of.get(*at).is_some_and(|takes| takes.kind.may_be(input)))
            .collect()
    };
    if told.iter().all(Vec::is_empty) {
        return (by_type().into_iter())
            .filter(|at| !of.get(*at).is_some_and(alone) || is_literal(of, *at, input))
            .collect();
    }
    if !matches!(input, Json::Object(_) | Json::Array(_)) {
        return by_type().into_iter().collect();
    }
    // The fields that tell them apart, in the order they are met, and which each has.
    let mut fields: Vec<&str> = Vec::new();
    for one in told.iter().flatten() {
        if !fields.contains(&one.field) {
            fields.push(one.field);
        }
    }
    let having = |field: &str| -> BTreeSet<usize> {
        let has =
            |at: &usize| (told.get(*at)).is_some_and(|by| by.iter().any(|one| one.field == field));
        (0..of.len()).filter(has).collect()
    };
    let naming = |field: &str, value: &Json| -> BTreeSet<usize> {
        let names = |at: &usize| {
            (told.get(*at)).is_some_and(|by| {
                by.iter()
                    .any(|one| one.field == field && one.value.is(value))
            })
        };
        (0..of.len()).filter(names).collect()
    };
    if let ([field], true) = (fields.as_slice(), told.iter().all(|by| !by.is_empty())) {
        return (input.field(field))
            .map(|value| naming(field, value).into_iter().collect())
            .unwrap_or_default();
    }
    let mut selected = by_type();
    // One every object told apart has, the one of most values: what it names is read alone.
    let every = told.iter().filter(|by| !by.is_empty()).count();
    let mut common: Option<(&str, usize)> = None;
    for field in &fields {
        let mut values: Vec<&Literal> = Vec::new();
        for one in told.iter().flatten().filter(|one| one.field == *field) {
            if !values.contains(&one.value) {
                values.push(one.value);
            }
        }
        if having(field).len() == every && common.is_none_or(|(_, most)| values.len() > most) {
            common = Some((field, values.len()));
        }
    }
    let mut direct = None;
    if let Some((field, value)) = common.and_then(|(field, _)| Some((field, input.field(field)?))) {
        let named = naming(field, value);
        if named.is_empty() {
            return selected.into_iter().collect();
        }
        selected.extend(named);
        direct = Some(field);
    } else {
        for field in &fields {
            if let Some(value) = input.field(field) {
                selected.extend(naming(field, value));
            }
        }
    }
    for field in fields.iter().filter(|field| Some(**field) != direct) {
        if let Some(value) = input.field(field) {
            let (having, naming) = (having(field), naming(field, value));
            selected.retain(|at| !having.contains(at) || naming.contains(at));
        }
    }
    selected.into_iter().collect()
}

fn is_literal(of: &[Takes], at: usize, input: &Json) -> bool {
    matches!(of.get(at).map(|takes| &takes.kind), Some(Kind::Literal { value, .. }) if value.is(input))
}

/// A field of one value that tells an object apart from the others.
#[derive(Clone, Copy, PartialEq)]
struct Told<'a> {
    field: &'a str,
    value: &'a Literal,
}

/// What tells it apart (`collectSentinels`): its fields of one value that may not be left out; for one of several, those
/// every one of them has.
fn told_by(takes: &Takes) -> Vec<Told<'_>> {
    match &takes.kind {
        Kind::Object { fields, .. } => (fields.iter())
            .filter(|field| !field.optional)
            .filter_map(|field| match &field.takes.kind {
                Kind::Literal { value, .. } => Some(Told {
                    field: &field.name,
                    value,
                }),
                _ => None,
            })
            .collect(),
        Kind::One { of } => {
            let mut each = of.iter().map(told_by);
            let first = each.next().unwrap_or_default();
            let others: Vec<Vec<Told<'_>>> = each.collect();
            (first.into_iter())
                .filter(|one| others.iter().all(|other| other.contains(one)))
                .collect()
        }
        _ => Vec::new(),
    }
}

impl Kind {
    /// Whether a value of `input`'s type may be read as it (`getCandidateTypes`).
    fn may_be(&self, input: &Json) -> bool {
        match self {
            Kind::String => matches!(input, Json::String(_)),
            Kind::Number => matches!(input, Json::Number(_)),
            Kind::Boolean => matches!(input, Json::Bool(_)),
            Kind::Null => matches!(input, Json::Null),
            Kind::Undefined => false,
            Kind::Unknown => true,
            Kind::Literal { value, .. } => matches!(
                (value, input),
                (Literal::String(_), Json::String(_))
                    | (Literal::Boolean(_), Json::Bool(_))
                    | (Literal::Number(_), Json::Number(_))
            ),
            Kind::List { .. } => matches!(input, Json::Array(_)),
            Kind::Object { fields, rest } if fields.is_empty() && rest.is_none() => {
                !matches!(input, Json::Null)
            }
            Kind::Object { .. } => matches!(input, Json::Object(_)),
            Kind::One { of } => of.iter().any(|one| one.kind.may_be(input)),
        }
    }
}
