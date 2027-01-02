//! An input read by what its tool takes, as Effect's schemas read one (SchemaAST.ts and SchemaIssue.ts): in the same order,
//! stopping at the same place, and refused in the same words.

use althar_kit::js;
use althar_rules::json::{Json, Object};

use super::union::candidates;
use super::{Check, How, Kind, Literal, Looks, Takes, script_pattern};
use crate::json::{Fields, quoted, said};

/// One thing wrong with an input: what was expected, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// The way to it from the input, outermost first.
    pub path: Vec<Step>,
    /// What is wrong, in Effect's words.
    pub message: String,
}

/// A step on the way to a value: a field of an object, or a place in a list.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// By its name.
    Field(String),
    /// By its place, from 0.
    Place(usize),
}

/// What is wrong with an input.
#[derive(Clone, Debug, PartialEq)]
pub struct Issues(pub Vec<Issue>);

impl Issues {
    fn one(message: impl Into<String>) -> Self {
        Self(vec![Issue {
            path: Vec::new(),
            message: message.into(),
        }])
    }

    fn expected(what: &str) -> Self {
        Self::one(format!("Expected {what}"))
    }

    /// The same, a step further from the input.
    fn at(mut self, step: &Step) -> Self {
        for issue in &mut self.0 {
            issue.path.insert(0, step.clone());
        }
        self
    }

    /// As Effect's default formatter writes them: a message, and under it the way to it.
    pub fn written(&self) -> String {
        let lines: Vec<String> = self.0.iter().map(Issue::written).collect();
        lines.join("\n")
    }
}

impl Issue {
    fn written(&self) -> String {
        if self.path.is_empty() {
            return self.message.clone();
        }
        let steps: String = (self.path.iter())
            .map(|step| match step {
                Step::Field(name) => format!("[{}]", quoted(name)),
                Step::Place(at) => format!("[{at}]"),
            })
            .collect();
        format!("{}\n  at {steps}", self.message)
    }
}

impl Takes {
    /// The input as its tool's call is given it, or what is wrong with it.
    pub fn read(&self, input: &Json, how: How) -> Result<Json, Issues> {
        let value = self.kind.read(input, how)?;
        let mut issues = Vec::new();
        for check in &self.checks {
            if !check.holds(&value) {
                issues.extend(Issues::expected(&check.expected).0);
                if !how.all {
                    break;
                }
            }
        }
        if issues.is_empty() {
            Ok(value)
        } else {
            Err(Issues(issues))
        }
    }

    /// What it expects, as a refusal names it.
    pub(super) fn expected(&self) -> String {
        match &self.kind {
            Kind::String => "string".to_owned(),
            Kind::Number => "number".to_owned(),
            Kind::Boolean => "boolean".to_owned(),
            Kind::Null => "null".to_owned(),
            Kind::Undefined => "undefined".to_owned(),
            Kind::Unknown => "unknown".to_owned(),
            Kind::Literal { value, .. } => value.expected(),
            Kind::List { .. } => "array".to_owned(),
            Kind::Object { fields, rest } if fields.is_empty() && rest.is_none() => {
                "object | array".to_owned()
            }
            Kind::Object { .. } => "object".to_owned(),
            Kind::One { of } if of.is_empty() => "never".to_owned(),
            Kind::One { of } => {
                let mut each: Vec<String> = Vec::new();
                for one in of {
                    let one = one.expected_of_one();
                    if !each.contains(&one) {
                        each.push(one);
                    }
                }
                each.join(" | ")
            }
        }
    }

    /// The same where it is one of several: an object is told apart by its fields of one value.
    fn expected_of_one(&self) -> String {
        if let Kind::Object { fields, .. } = &self.kind {
            let told: Vec<String> = (fields.iter())
                .filter_map(|field| match &field.takes.kind {
                    Kind::Literal { value, .. } => Some(format!(
                        "readonly {}{}: {}",
                        quoted(&field.name),
                        if field.optional { "?" } else { "" },
                        value.expected()
                    )),
                    _ => None,
                })
                .collect();
            if !told.is_empty() {
                return format!("{{ {}, ... }}", told.join(", "));
            }
        }
        self.expected()
    }
}

impl Kind {
    fn read(&self, input: &Json, how: How) -> Result<Json, Issues> {
        let as_it_is = |fits: bool, expected: &str| {
            if fits {
                Ok(input.clone())
            } else {
                Err(Issues::expected(expected))
            }
        };
        match self {
            Kind::String => as_it_is(matches!(input, Json::String(_)), "string"),
            Kind::Number => as_it_is(matches!(input, Json::Number(_)), "number"),
            Kind::Boolean => as_it_is(matches!(input, Json::Bool(_)), "boolean"),
            Kind::Null => as_it_is(matches!(input, Json::Null), "null"),
            // Nothing in JSON is undefined: a field that is absent never comes to be read.
            Kind::Undefined => as_it_is(false, "undefined"),
            Kind::Unknown => Ok(input.clone()),
            Kind::Literal { value, read_as } => {
                as_it_is(value.is(input), &value.expected())?;
                Ok(read_as.as_ref().unwrap_or(value).json())
            }
            Kind::List { of } => {
                let Json::Array(items) = input else {
                    return Err(Issues::expected("array"));
                };
                let mut reading = Reading::new(how);
                let mut read = Vec::with_capacity(items.len());
                for (at, item) in items.iter().enumerate() {
                    if let Some(item) = reading.step(of, item, &Step::Place(at))? {
                        read.push(item);
                    }
                }
                reading.done(Json::Array(read))
            }
            Kind::Object { fields, rest } if fields.is_empty() && rest.is_none() => {
                as_it_is(!matches!(input, Json::Null), "object | array")
            }
            Kind::Object { fields, rest } => {
                let Json::Object(given) = input else {
                    return Err(Issues::expected("object"));
                };
                read_object(fields, rest.as_deref(), given, how)
            }
            Kind::One { of } => {
                let mut issues = Vec::new();
                for at in candidates(of, input) {
                    let Some(one) = of.get(at) else { continue };
                    match one.read(input, how) {
                        Ok(read) => return Ok(read),
                        Err(found) => issues.extend(found.0),
                    }
                }
                if issues.is_empty() {
                    let expected = of.iter().map(Takes::expected_of_one);
                    let mut each: Vec<String> = Vec::new();
                    for one in expected {
                        if !each.contains(&one) {
                            each.push(one);
                        }
                    }
                    return Err(Issues::expected(&each.join(" | ")));
                }
                Err(Issues(issues))
            }
        }
    }
}

fn read_object(
    fields: &[super::Field],
    rest: Option<&Takes>,
    given: &Object,
    how: How,
) -> Result<Json, Issues> {
    let mut reading = Reading::new(how);
    let named = |name: &str| fields.iter().any(|field| field.name == name);
    if how.no_more && rest.is_none() {
        for name in given.keys() {
            if !named(name) {
                reading.wrong(
                    Issues::one("Expected no excess property").at(&Step::Field(name.to_owned())),
                )?;
            }
        }
    }
    let mut read = Fields::default();
    for field in fields {
        let step = Step::Field(field.name.clone());
        match given.get(&field.name) {
            Some(value) => {
                if let Some(value) = reading.step(&field.takes, value, &step)? {
                    read.put(field.name.clone(), value);
                }
            }
            None if field.optional => {}
            None => reading.wrong(Issues::one("Missing key").at(&step))?,
        }
    }
    if let Some(rest) = rest {
        for (name, value) in given.entries() {
            let value = reading.step(rest, value, &Step::Field(name.to_owned()))?;
            if let Some(value) = value.filter(|_| !named(name)) {
                read.put(name.to_owned(), value);
            }
        }
    }
    reading.done(read.object())
}

/// A list's or an object's reading, value by value: over at the first issue, or with every one kept.
struct Reading {
    how: How,
    issues: Vec<Issue>,
}

impl Reading {
    fn new(how: How) -> Self {
        Self {
            how,
            issues: Vec::new(),
        }
    }

    fn wrong(&mut self, issues: Issues) -> Result<(), Issues> {
        if !self.how.all {
            return Err(issues);
        }
        self.issues.extend(issues.0);
        Ok(())
    }

    fn step(&mut self, takes: &Takes, value: &Json, step: &Step) -> Result<Option<Json>, Issues> {
        match takes.read(value, self.how) {
            Ok(read) => Ok(Some(read)),
            Err(issues) => self.wrong(issues.at(step)).map(|()| None),
        }
    }

    fn done(self, read: Json) -> Result<Json, Issues> {
        if self.issues.is_empty() {
            Ok(read)
        } else {
            Err(Issues(self.issues))
        }
    }
}

impl Literal {
    pub(super) fn is(&self, value: &Json) -> bool {
        match (self, value) {
            (Literal::String(one), Json::String(other)) => one == other,
            (Literal::Boolean(one), Json::Bool(other)) => one == other,
            (Literal::Number(one), Json::Number(other)) => one == other,
            _ => false,
        }
    }

    fn json(&self) -> Json {
        match self {
            Literal::String(text) => Json::String(text.clone()),
            Literal::Boolean(value) => Json::Bool(*value),
            Literal::Number(value) => Json::Number(*value),
        }
    }

    fn expected(&self) -> String {
        match self {
            Literal::String(text) => quoted(text),
            other => said(&other.json()),
        }
    }
}

/// The largest whole number JavaScript counts to one by one: `Number.MAX_SAFE_INTEGER`.
const MOST_SAFE: f64 = 9_007_199_254_740_991.0;

impl Check {
    fn holds(&self, value: &Json) -> bool {
        let long = || match value {
            Json::String(text) => js::length(text),
            Json::Array(items) => items.len(),
            _ => 0,
        };
        match (&self.looks, value) {
            (Looks::Integer(true), Json::Number(value)) => {
                value.fract() == 0.0 && value.abs() <= MOST_SAFE
            }
            (Looks::Least(least), _) => long() >= *least,
            (Looks::Most(most), _) => long() <= *most,
            (Looks::Between([least, most]), Json::Number(value)) => least <= value && value <= most,
            (Looks::Pattern(pattern), Json::String(text)) => pattern.test(text),
            (Looks::ReadsAsPattern(field), Json::Object(fields)) => {
                let text = |name: &str| fields.get(name).and_then(Json::text);
                text("match") != Some("matches") || text(field).is_some_and(script_pattern::reads)
            }
            // Read as its type already, a value is of the kind its check looks at.
            _ => false,
        }
    }
}
