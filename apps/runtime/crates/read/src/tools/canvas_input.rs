//! What the canvases' tools read of what an agent gives them, field by field as they go, and why they refuse it, whole in words
//! for the agent (`textIn`, `nameIn` and the rest, packages/runtime/src/coordinator/canvases/canvases.ts).

use althar_kit::js::{length, trim};
use althar_rules::json::Json;
use althar_tools::failure::Failure;

/// The most characters a canvas's name has.
const NAME: usize = 60;

/// What the canvases' tools fail with, other than by refusing, is in the log alone.
pub fn died(error: impl std::fmt::Display) -> Failure {
    Failure::Died(error.to_string())
}

pub fn refuse(why: impl Into<String>) -> Failure {
    Failure::Refused(why.into())
}

/// A field of what the agent gave; none for null, as for one left out.
pub fn field<'a>(input: &'a Option<Json>, key: &str) -> Option<&'a Json> {
    let value = input.as_ref().and_then(|input| input.field(key));
    value.filter(|value| !matches!(value, Json::Null))
}

pub fn flag(input: &Option<Json>, key: &str, otherwise: bool) -> Result<bool, Failure> {
    match field(input, key) {
        None => Ok(otherwise),
        Some(Json::Bool(flag)) => Ok(*flag),
        Some(_) => Err(refuse(format!("{key} should be true or false."))),
    }
}

/// Words, no longer than so many characters; none for what is all space.
pub fn text<'a>(
    input: &'a Option<Json>,
    key: &str,
    longest: usize,
) -> Result<Option<&'a str>, Failure> {
    let Some(value) = field(input, key) else {
        return Ok(None);
    };
    let Some(text) = value.text().map(trim) else {
        return Err(refuse(format!("{key} should be text.")));
    };
    let long = length(text);
    if long > longest {
        let why = format!("{key} is {long} characters long; it can be at most {longest}.");
        return Err(refuse(why));
    }
    if text.contains('\0') {
        return Err(refuse(format!("{key} can’t hold a null character.")));
    }
    Ok((!text.is_empty()).then_some(text))
}

/// A version's number, or a size in pixels: a whole number, none left out.
fn whole(value: &Json, from: f64, to: f64) -> Option<f64> {
    let Json::Number(number) = *value else {
        return None;
    };
    (number.fract() == 0.0 && number >= from && number <= to).then_some(number)
}

/// A version's number.
pub fn version(input: &Option<Json>, key: &str) -> Result<Option<f64>, Failure> {
    let wrong = || refuse(format!("{key} should be a version’s number, such as 3."));
    let read = |value| whole(value, 1.0, f64::MAX).ok_or_else(wrong);
    field(input, key).map(read).transpose()
}

/// A size, in pixels a board may have.
pub fn pixels(input: &Option<Json>, key: &str) -> Result<Option<f64>, Failure> {
    let wrong = || {
        refuse(format!(
            "{key} should be whole pixels, from 120 to 10000, such as 390."
        ))
    };
    let read = |value| whole(value, 120.0, 10_000.0).ok_or_else(wrong);
    field(input, key).map(read).transpose()
}

/// Lowercase words, with one hyphen between two.
pub fn is_name(name: &str) -> bool {
    let word = |word: &str| {
        !word.is_empty()
            && (word.bytes()).all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    name.len() <= NAME && name.split('-').all(word)
}

/// A canvas's name.
pub fn name(input: &Option<Json>, key: &str) -> Result<String, Failure> {
    let Some(name) = text(input, key, 200)? else {
        return Err(refuse(format!(
            "Give the canvas’s {key}, in lowercase words and hyphens, such as login-flow."
        )));
    };
    if is_name(name) {
        return Ok(name.to_owned());
    }
    Err(refuse(format!(
        "{name} isn’t a canvas’s name: lowercase letters, digits and single hyphens, at most {NAME} characters, such as login-flow."
    )))
}

pub fn plural(many: f64, one: &str, others: &str) -> String {
    format!("{many} {}", if many == 1.0 { one } else { others })
}

/// Whose a version is, or a copy.
pub fn whose(coordinator: bool, task: Option<&str>) -> String {
    if coordinator {
        "the coordinator".to_owned()
    } else {
        format!("the lead of {}", task.unwrap_or("a task"))
    }
}
