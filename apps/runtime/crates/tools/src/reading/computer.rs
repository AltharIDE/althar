//! What a call of the `computer` tool asks, or what is wrong with it, in words a lead can correct it by: the field, what it
//! needs, and an example (packages/runtime/src/kit/bridges/computerBridge.ts). Its operations come with the catalog.

use std::sync::LazyLock;

use althar_kit::js;
use althar_rules::json::Json;
use regex::Regex;

use crate::catalog::{Catalog, Operation};
use crate::json::{said, written};
use crate::takes::How;

const POINT: &str = r#"a point {"x":120,"y":40} in whole pixels of the latest screenshot"#;

/// How a pattern reads to the one who gave what it didn't match.
const PLAINLY: [(&str, &str); 3] = [
    (
        "a string matching the RegExp ^[0-9a-f-]{36}$",
        r#"an id Althar gave (a UUID) or "desktop""#,
    ),
    (
        "a string matching the RegExp ^e[1-9][0-9]{0,3}$",
        r#"an element reference such as "e4""#,
    ),
    (
        "a string matching the RegExp ^[A-Za-z0-9_+.-]{1,32}$",
        r#"a key name such as "cmd", "space" or "return""#,
    ),
];

/// A step of a field's way, as the formatter writes one.
static STEP: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"\[(?:"([^"]+)"|([0-9]+))\]"#).ok());

pub fn read(catalog: &Catalog, input: &Json) -> Result<Json, String> {
    let operations = &catalog.computer;
    let known = || {
        let known: Vec<&str> = operations.iter().map(|one| one.op.as_str()).collect();
        known.join(", ")
    };
    let Some(op) = input.field("op") else {
        return Err(format!(
            r#"Give op, one of: {}. Start with {{"op":"status"}}."#,
            known()
        ));
    };
    let Some(operation) = operations.iter().find(|one| op.text() == Some(&one.op)) else {
        return Err(format!(
            r#""{}" isn't a computer operation. op is one of: {}."#,
            said(op),
            known()
        ));
    };
    let how = How {
        all: true,
        no_more: true,
    };
    operation.takes.read(input, how).map_err(|issues| {
        let problems = problems(operation, input, &issues.written());
        let problems = if problems.is_empty() {
            "its arguments are invalid"
        } else {
            &problems
        };
        format!(
            "{}: {problems}. For example {}.",
            operation.op, operation.example
        )
    })
}

/// What each field has wrong, once, in the order they are first met. It reads what the formatter wrote, a message and then
/// the field it is at, as the TypeScript does, so a name with a quote in it is misread here as there.
fn problems(operation: &Operation, input: &Json, wrong: &str) -> String {
    let op = &operation.op;
    let mut problems: Vec<(String, String)> = Vec::new();
    let mut say =
        |name: String, problem: String| match problems.iter_mut().find(|(one, _)| *one == name) {
            Some(one) => one.1 = problem,
            None => problems.push((name, problem)),
        };
    let mut lines = wrong.split('\n').peekable();
    while let Some(line) = lines.next() {
        let mut message = js::trim(line).to_owned();
        for (pattern, plainly) in PLAINLY {
            message = message.replace(pattern, plainly);
        }
        let way = lines.next_if(|next| {
            js::trim(next)
                .strip_prefix("at ")
                .is_some_and(|way| !way.is_empty())
        });
        let way: Vec<Way> = way.map(way_of).unwrap_or_default();
        let top = way.first().map(Way::name).unwrap_or_default();
        let name: String = (way.iter().enumerate())
            .map(|(at, one)| match one {
                Way::Place(place) => format!("[{place}]"),
                Way::Field(name) if at == 0 => name.clone(),
                Way::Field(name) => format!(".{name}"),
            })
            .collect();
        // A place is an element or a point: one line for it, rather than one for each it could have been.
        let place = match (top.as_str(), op.as_str()) {
            ("at", "scroll") | ("from" | "to", _) => Some(POINT.to_owned()),
            ("at", _) => Some(format!(
                r#"an element of the latest observation, {{"element":"e4"}}, or {POINT}"#
            )),
            _ => None,
        };
        if let (Some(place), Some(given)) = (place, input.field(&top)) {
            say(top.clone(), format!("{top}: {place}, got {}", quote(given)));
            continue;
        }
        let given = way.iter().try_fold(input, |inside, one| match one {
            Way::Field(name) => inside.field(name),
            Way::Place(at) => inside.array()?.get(*at),
        });
        let problem = match message.as_str() {
            "Missing key" => format!("{name} is missing"),
            "Expected no excess property" => format!("{op} takes no {name}"),
            _ if name.is_empty() => message,
            _ => match given {
                Some(given) => format!("{name}: {message}, got {}", quote(given)),
                None => format!("{name}: {message}"),
            },
        };
        say(name, problem);
    }
    let problems: Vec<String> = problems.into_iter().map(|(_, problem)| problem).collect();
    problems.join("; ")
}

/// What was given, at most its first 80 characters.
fn quote(given: &Json) -> String {
    js::slice_to(&written(given), 80)
}

enum Way {
    Field(String),
    Place(usize),
}

impl Way {
    fn name(&self) -> String {
        match self {
            Way::Field(name) => name.clone(),
            Way::Place(at) => at.to_string(),
        }
    }
}

fn way_of(line: &str) -> Vec<Way> {
    let Some(step) = STEP.as_ref() else {
        return Vec::new();
    };
    (step.captures_iter(line))
        .filter_map(|found| match (found.get(1), found.get(2)) {
            (Some(name), _) => Some(Way::Field(name.as_str().to_owned())),
            (None, Some(at)) => at.as_str().parse().ok().map(Way::Place),
            _ => None,
        })
        .collect()
}
