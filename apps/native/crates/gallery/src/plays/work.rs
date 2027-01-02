//! What a play works out from the page, worked out as the browser would (`data/README.md`, "Expressions"): the play's
//! own JavaScript, as `bun run plays` writes it, over the elements a frame drew. Only what plays use is known here; what
//! isn't stops the play, saying so, and never comes to something else.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui_kit::{Bounds, Pixels, point, px};
use regex::Regex;
use serde_json::{Value, json};

use super::{
    actions::Mock,
    driver::{Driver, Run, Stop, fails},
    host::Host,
    page::{Page, number_text},
    script::{Spy, Target, collapse, pattern_of},
    selectors::Selector,
    targets::{self, Element, Found},
    values,
};

/// A value of the play's.
#[derive(Clone, Debug)]
pub enum Val {
    Undefined,
    /// `null`, a boolean, a number, words, and what expect's matchers are written as (`{ "$anything": true }`).
    Json(Value),
    Element(Element),
    List(Vec<Val>),
    Object(Vec<(String, Val)>),
    Rect(Bounds<Pixels>),
    /// An element's inline style, its computed one, and its `data-*`.
    Style(Element),
    Computed(Element),
    Dataset(Element),
    Pattern {
        pattern: Regex,
        global: bool,
    },
    Fn(Rc<Closure>),
    /// Something of the browser's (`Math`, `Array`, `getComputedStyle`).
    Global(String),
    /// A mock's calls, by the name the story's log has them under.
    Mock(Vec<Value>),
}

/// A function of the play's, with the names round it.
#[derive(Debug)]
pub struct Closure {
    said: Value,
    names: Names,
}

/// The names an expression reads, a function's own over those round it.
#[derive(Clone, Debug, Default)]
pub struct Names(Rc<Scope>);

#[derive(Debug, Default)]
struct Scope {
    own: RefCell<HashMap<String, Val>>,
    up: Option<Names>,
}

impl Names {
    fn under(&self) -> Names {
        Names(Rc::new(Scope {
            own: RefCell::default(),
            up: Some(self.clone()),
        }))
    }

    pub fn set(&self, name: &str, value: Val) {
        self.0.own.borrow_mut().insert(name.to_owned(), value);
    }

    fn get(&self, name: &str) -> Option<Val> {
        let own = self.0.own.borrow().get(name).cloned();
        own.or_else(|| self.0.up.as_ref()?.get(name))
    }

    /// Sets a name again where it was made; whether it was.
    fn again(&self, name: &str, value: Val) -> bool {
        if self.0.own.borrow().contains_key(name) {
            self.set(name, value);
            return true;
        }
        self.0.up.as_ref().is_some_and(|up| up.again(name, value))
    }
}

impl Val {
    fn text(text: impl Into<String>) -> Val {
        Val::Json(Value::String(text.into()))
    }

    fn number(number: f64) -> Val {
        // A whole number is one in the JSON too, so it compares and reads as JavaScript's does.
        Val::Json(match number.fract() == 0. && number.abs() < 1e15 {
            true => json!(number as i64),
            false => json!(number),
        })
    }

    fn or_null(value: Option<Val>) -> Val {
        value.unwrap_or(Val::Json(Value::Null))
    }

    fn nothing(&self) -> bool {
        matches!(self, Val::Undefined | Val::Json(Value::Null))
    }

    pub fn truthy(&self) -> bool {
        match self {
            Val::Undefined => false,
            Val::Json(value) => match value {
                Value::Null => false,
                Value::Bool(yes) => *yes,
                Value::Number(number) => number.as_f64().is_some_and(|n| n != 0. && !n.is_nan()),
                Value::String(text) => !text.is_empty(),
                _ => true,
            },
            _ => true,
        }
    }

    pub fn as_number(&self) -> f64 {
        match self {
            Val::Json(Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
            Val::Json(Value::Null) => 0.,
            Val::Json(Value::Bool(yes)) => f64::from(u8::from(*yes)),
            Val::Json(Value::String(text)) if text.trim().is_empty() => 0.,
            Val::Json(Value::String(text)) => text.trim().parse().unwrap_or(f64::NAN),
            // What a script writes for a number JSON hasn't.
            Val::Json(Value::Object(object)) => match object.get("$number").and_then(Value::as_str)
            {
                Some("Infinity") => f64::INFINITY,
                Some("-Infinity") => f64::NEG_INFINITY,
                _ => f64::NAN,
            },
            _ => f64::NAN,
        }
    }

    fn as_text(&self) -> String {
        match self {
            Val::Undefined => "undefined".into(),
            Val::Json(Value::String(text)) => text.clone(),
            Val::Json(Value::Number(number)) => number_text(number.as_f64().unwrap_or(f64::NAN)),
            Val::Json(value) => value.to_string(),
            Val::List(list) => (list.iter())
                .map(|one| {
                    if one.nothing() {
                        String::new()
                    } else {
                        one.as_text()
                    }
                })
                .collect::<Vec<_>>()
                .join(","),
            other => format!("{other:?}"),
        }
    }

    fn words(&self) -> Option<&str> {
        match self {
            Val::Json(Value::String(text)) => Some(text),
            _ => None,
        }
    }

    /// As JSON, for expect to compare: what a value of the page's isn't is said as itself.
    pub fn json(&self) -> Value {
        match self {
            Val::Undefined => Value::Null,
            Val::Json(value) => value.clone(),
            Val::List(list) => Value::Array(list.iter().map(Val::json).collect()),
            Val::Object(entries) => Value::Object(
                (entries.iter())
                    .map(|(key, value)| (key.clone(), value.json()))
                    .collect(),
            ),
            other => json!({ "$object": format!("{other:?}") }),
        }
    }

    pub fn list(self) -> Run<Vec<Val>> {
        match self {
            Val::List(list) => Ok(list),
            Val::Json(Value::Array(list)) => Ok(list.into_iter().map(Val::Json).collect()),
            Val::Json(Value::String(text)) => {
                Ok(text.chars().map(|one| Val::text(one.to_string())).collect())
            }
            other => fails(format!("not a list: {other:?}")),
        }
    }

    pub fn said(&self) -> String {
        match self {
            Val::Json(value) => value.to_string(),
            Val::Undefined => "undefined".into(),
            Val::List(_) | Val::Object(_) => self.json().to_string(),
            other => format!("{other:?}"),
        }
    }
}

/// `===`.
fn same(page: &Page, one: &Val, two: &Val) -> bool {
    match (one, two) {
        (Val::Undefined, Val::Undefined) => true,
        (Val::Json(one), Val::Json(two)) => match (one.as_f64(), two.as_f64()) {
            (Some(one), Some(two)) => one == two,
            _ => one == two,
        },
        (Val::Element(one), Val::Element(two)) => targets::same(page, one, two),
        _ => false,
    }
}

fn index_of(at: f64, len: usize) -> usize {
    match at < 0. {
        true => (len as f64 + at).max(0.) as usize,
        false => (at as usize).min(len),
    }
}

/// `property` as a style has it: `transitionDuration` is `transition-duration`.
fn kebab(property: &str) -> String {
    let mut out = String::new();
    for char in property.chars() {
        if char.is_uppercase() {
            out.push('-');
        }
        out.extend(char.to_lowercase());
    }
    out
}

/// `parseFloat`: the number a text starts with.
fn parse_float(text: &str) -> f64 {
    let text = text.trim_start();
    (1..=text.len())
        .rev()
        .filter(|end| text.is_char_boundary(*end))
        .find_map(|end| {
            let start = &text[..end];
            start
                .ends_with(|c: char| c.is_ascii_digit() || c == '.')
                .then(|| start.parse().ok())
                .flatten()
        })
        .unwrap_or(f64::NAN)
}

/// What a pattern's replacement says, JavaScript's `$1` as the `regex` crate's `${1}`.
fn replacement(text: &str) -> String {
    let digits = Regex::new(r"\$(\d)").expect("a pattern of its own");
    digits.replace_all(text, "$${$1}").into_owned()
}

impl<H: Host> Driver<'_, H> {
    /// What an expression comes to, on the page as the last frame drew it.
    pub(super) fn work(&mut self, said: &Value, names: &Names) -> Run<Val> {
        let Some((kind, of)) = said.as_object().and_then(|one| one.iter().next()) else {
            return fails(format!("an expression native can't read: {said}"));
        };
        let part = |at: usize| &of[at];
        // `fn` and `is` or `does`, `q` and `maybe` stand together, in whichever order they were written.
        if said.get("fn").is_some() {
            return Ok(Val::Fn(Rc::new(Closure {
                said: said.clone(),
                names: names.clone(),
            })));
        }
        if let Some(target) = said.get("q") {
            let target = self.target_of(target, names)?;
            let maybe = said["maybe"] == Value::Bool(true);
            return match self.query(&target, maybe)?.map_err(Stop::Play)? {
                Found::One(one) => Ok(Val::or_null(one.map(Val::Element))),
                Found::Many(list) => Ok(Val::List(list.into_iter().map(Val::Element).collect())),
            };
        }
        if said.get("spy").is_some() {
            let spy = Spy::read(said, "spy").map_err(|error| Stop::Play(format!("{error:#}")))?;
            let name = match self.mock(&spy) {
                Mock::Own(name) => name,
                _ => return fails(format!("native can't read the calls of {}", spy.path)),
            };
            let forgotten = self.cleared.get(&name).copied().unwrap_or(0);
            let calls = self.drawing.calls.of(&name).into_iter().skip(forgotten);
            return Ok(Val::Mock(
                calls.map(|call| Value::Array(call.args)).collect(),
            ));
        }
        match kind.as_str() {
            "v" => literal(of),
            "n" => match names.get(of.as_str().unwrap_or_default()) {
                Some(value) => Ok(value),
                None => fails(format!("nothing is kept as {of}")),
            },
            "one" => {
                let mut found = self.work(of, names)?.list()?;
                match found.len() {
                    1 => Ok(found.remove(0)),
                    0 => fails("found nothing"),
                    many => fails(format!("found {many}, not one")),
                }
            }
            "rect" => match self.boxes.get(of.as_str().unwrap_or_default()) {
                Some(bounds) => Ok(Val::Rect(*bounds)),
                None => fails(format!("no box was kept as {of}")),
            },
            "m" => {
                let measure =
                    super::script::measure(of).map_err(|error| Stop::Play(format!("{error:#}")))?;
                Ok(Val::number(self.measure(&measure)?))
            }
            "global" => Ok(Val::Global(of.as_str().unwrap_or_default().to_owned())),
            "get" => {
                let from = self.work(part(0), names)?;
                let key = match part(1) {
                    Value::String(key) => key.clone(),
                    key => self.work(key, names)?.as_text(),
                };
                self.member(from, &key)
            }
            "do" => {
                let from = self.work(part(0), names)?;
                let method = part(1).as_str().unwrap_or_default();
                // `a?.b()` as `a.b()`: nothing of nothing.
                if from.nothing() {
                    return Ok(Val::Undefined);
                }
                let given = self.each(part(2), names)?;
                self.method(from, method, given)
            }
            "call" => {
                let callee = self.work(part(0), names)?;
                let given = self.each(part(1), names)?;
                self.call(&callee, given)
            }
            "pick" => {
                let holds = self.work(part(0), names)?.truthy();
                self.work(part(if holds { 1 } else { 2 }), names)
            }
            "list" => {
                let mut list = Vec::new();
                for one in of.as_array().into_iter().flatten() {
                    match one.get("spread") {
                        Some(all) => list.extend(self.work(all, names)?.list()?),
                        None => list.push(self.work(one, names)?),
                    }
                }
                Ok(Val::List(list))
            }
            "object" => {
                let mut entries: Vec<(String, Val)> = Vec::new();
                let mut put = |key: String, value: Val| {
                    entries.retain(|(name, _)| *name != key);
                    entries.push((key, value));
                };
                for one in of.as_array().into_iter().flatten() {
                    match one.get("spread") {
                        Some(all) => match self.work(all, names)? {
                            Val::Object(all) => {
                                all.into_iter().for_each(|(key, value)| put(key, value));
                            }
                            Val::Json(Value::Object(all)) => {
                                (all.into_iter())
                                    .for_each(|(key, value)| put(key, Val::Json(value)));
                            }
                            other => return fails(format!("not an object: {other:?}")),
                        },
                        None => {
                            let value = self.work(&one[1], names)?;
                            put(one[0].as_str().unwrap_or_default().to_owned(), value);
                        }
                    }
                }
                Ok(Val::Object(entries))
            }
            "op" => self.operator(part(0).as_str().unwrap_or_default(), part(1), of, names),
            _ => fails(format!("an expression native can't work out: {said}")),
        }
    }

    fn each(&mut self, list: &Value, names: &Names) -> Run<Vec<Val>> {
        (list.as_array().into_iter().flatten())
            .map(|one| self.work(one, names))
            .collect()
    }

    fn operator(&mut self, operator: &str, left: &Value, of: &Value, names: &Names) -> Run<Val> {
        let a = self.work(left, names)?;
        let yes = |yes: bool| Ok(Val::Json(Value::Bool(yes)));
        match operator {
            "!" => return yes(!a.truthy()),
            "&&" if !a.truthy() => return Ok(a),
            "||" if a.truthy() => return Ok(a),
            "??" if !a.nothing() => return Ok(a),
            _ => {}
        }
        let b = self.work(&of[2], names)?;
        if matches!(operator, "&&" | "||" | "??") {
            return Ok(b);
        }
        let loose = operator.len() == 2 && a.nothing() && b.nothing();
        if let (Some(a), Some(b)) = (a.words(), b.words())
            && matches!(operator, "<" | "<=" | ">" | ">=")
        {
            return yes(match operator {
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                _ => a >= b,
            });
        }
        let (x, y) = (a.as_number(), b.as_number());
        match operator {
            "===" | "==" => yes(loose || same(self.page()?, &a, &b)),
            "!==" | "!=" => yes(!(loose || same(self.page()?, &a, &b))),
            "<" => yes(x < y),
            "<=" => yes(x <= y),
            ">" => yes(x > y),
            ">=" => yes(x >= y),
            "+" if a.words().is_some() || b.words().is_some() => {
                Ok(Val::text(a.as_text() + &b.as_text()))
            }
            "+" => Ok(Val::number(x + y)),
            "-" => Ok(Val::number(x - y)),
            "*" => Ok(Val::number(x * y)),
            "/" => Ok(Val::number(x / y)),
            "%" => Ok(Val::number(x % y)),
            other => fails(format!("native has no operator {other}")),
        }
    }

    /// A function of the play's called, or one of the browser's.
    fn call(&mut self, callee: &Val, given: Vec<Val>) -> Run<Val> {
        let first = || given.first().cloned().unwrap_or(Val::Undefined);
        let closure = match callee {
            Val::Fn(closure) => closure.clone(),
            Val::Global(name) => {
                return match (name.as_str(), first()) {
                    ("getComputedStyle", Val::Element(element)) => Ok(Val::Computed(element)),
                    ("String", value) => Ok(Val::text(value.as_text())),
                    ("Number", value) => Ok(Val::number(value.as_number())),
                    ("Boolean", value) => Ok(Val::Json(Value::Bool(value.truthy()))),
                    ("parseFloat", value) => Ok(Val::number(parse_float(&value.as_text()))),
                    ("parseInt", value) => Ok(Val::number(parse_float(&value.as_text()).trunc())),
                    (name, value) => fails(format!("native can't call {name} of {value:?}")),
                };
            }
            other => return fails(format!("not a function: {other:?}")),
        };
        let names = closure.names.under();
        for (at, pattern) in closure.said["fn"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            bind(
                pattern,
                given.get(at).cloned().unwrap_or(Val::Undefined),
                &names,
            )?;
        }
        match closure.said.get("is") {
            Some(is) => self.work(is, &names),
            None => Ok(self
                .does(&closure.said["does"], &names)?
                .unwrap_or(Val::Undefined)),
        }
    }

    /// A function's statements run: what it returns, if it does.
    fn does(&mut self, steps: &Value, names: &Names) -> Run<Option<Val>> {
        for step in steps.as_array().into_iter().flatten() {
            if let Some(returned) = step.get("ret") {
                return self.work(returned, names).map(Some);
            } else if let Some(pattern) = step.get("let") {
                let value = self.work(&step["be"], names)?;
                bind(pattern, value, names)?;
            } else if let Some(name) = step.get("set").and_then(Value::as_str) {
                let value = self.work(&step["be"], names)?;
                if !names.again(name, value) {
                    return fails(format!("nothing is kept as {name}"));
                }
            } else if let Some(test) = step.get("when") {
                let holds = self.work(test, names)?.truthy();
                let ended = self.does(&step[if holds { "yes" } else { "no" }], &names.under())?;
                if ended.is_some() {
                    return Ok(ended);
                }
            } else if let Some(pattern) = step.get("for") {
                for one in self.work(&step["of"], names)?.list()? {
                    let inner = names.under();
                    bind(pattern, one, &inner)?;
                    let ended = self.does(&step["do"], &inner)?;
                    if ended.is_some() {
                        return Ok(ended);
                    }
                }
            } else if let Some(why) = step.get("throw") {
                return fails(format!("the play fails: {why}"));
            } else {
                return fails(format!("a statement native can't run: {step}"));
            }
        }
        Ok(None)
    }

    /// `from.key`.
    fn member(&mut self, from: Val, key: &str) -> Run<Val> {
        let place = key.parse::<usize>().ok();
        match from {
            Val::Undefined | Val::Json(Value::Null) => Ok(Val::Undefined),
            Val::List(list) => match (key, place) {
                ("length", _) => Ok(Val::number(list.len() as f64)),
                (_, Some(at)) => Ok(list.into_iter().nth(at).unwrap_or(Val::Undefined)),
                _ => fails(format!("native knows no {key} of a list")),
            },
            Val::Object(entries) => Ok((entries.into_iter())
                .find(|(name, _)| name == key)
                .map_or(Val::Undefined, |(_, value)| value)),
            Val::Json(Value::Array(list)) => {
                self.member(Val::List(list.into_iter().map(Val::Json).collect()), key)
            }
            Val::Json(Value::String(text)) if key == "length" => {
                Ok(Val::number(text.encode_utf16().count() as f64))
            }
            Val::Json(Value::String(text)) => Ok(place
                .and_then(|at| text.chars().nth(at))
                .map_or(Val::Undefined, |one| Val::text(one.to_string()))),
            Val::Json(value) => Ok(value
                .get(key)
                .map_or(Val::Undefined, |value| Val::Json(value.clone()))),
            Val::Rect(bounds) => Ok(match super::checks::side_of(bounds, key) {
                Ok(side) => Val::number(side),
                Err(_) => Val::Undefined,
            }),
            Val::Mock(calls) => match key {
                "mock" => Ok(Val::Object(vec![(
                    "calls".into(),
                    Val::Json(Value::Array(calls)),
                )])),
                _ => fails(format!("native knows no {key} of a mock")),
            },
            Val::Style(element) => self.styled(&element, &kebab(key), true),
            Val::Computed(element) => self.styled(&element, &kebab(key), false),
            Val::Dataset(element) => {
                let name = format!("data-{}", kebab(key));
                let value = self.attribute(&element, &name)?;
                Ok(value.map_or(Val::Undefined, Val::text))
            }
            Val::Element(element) => self.element_member(element, key),
            Val::Pattern { .. } | Val::Fn(_) | Val::Global(_) => {
                fails(format!("native knows no {key} of {from:?}"))
            }
        }
    }

    /// A property of an element's inline style (`""` where it isn't set) or of its computed one.
    fn styled(&mut self, element: &Element, property: &str, inline: bool) -> Run<Val> {
        let page = self.page()?;
        let Some(at) = targets::dom_of(page, element) else {
            return fails("native has no style for it: the CSS engine didn't draw it");
        };
        let of = |at: usize| {
            let dom = &page.dom[at];
            let kept = if inline { &dom.style } else { &dom.computed };
            (kept.iter())
                .find(|(name, _)| name.as_ref() == property)
                .map(|(_, value)| value.trim().to_owned())
        };
        // A component drawn as an element of its consumer's wears that element's style: one element on the page.
        let value = match page.worn(at) {
            Some(worn) if !inline && matches!(property, "overflow" | "text-overflow") => of(worn)
                .filter(|value| !matches!(value.as_str(), "visible" | "clip"))
                .or_else(|| of(at)),
            _ => of(at),
        };
        match (value, inline) {
            (Some(value), _) => Ok(Val::text(value)),
            (None, true) => Ok(Val::text("")),
            (None, false) => fails(format!("native keeps no computed {property}")),
        }
    }

    fn element_member(&mut self, element: Element, key: &str) -> Run<Val> {
        // Those round it in the document, as the CSS engine drew them.
        let around = |page: &Page, beside: &dyn Fn(usize, &[usize]) -> Option<usize>| {
            let Some(at) = targets::dom_of(page, &element) else {
                return Err(Stop::Play(
                    "native can't walk the document from it: the CSS engine didn't draw it".into(),
                ));
            };
            let children = |of: Option<usize>| -> Vec<usize> {
                (0..page.dom.len())
                    .filter(|one| page.dom[*one].parent == of)
                    .collect()
            };
            let parent = page.dom[at].parent;
            let found = match key {
                "children" | "childElementCount" | "firstElementChild" | "lastElementChild" => {
                    children(Some(at))
                }
                "parentElement" | "parentNode" => parent.into_iter().collect(),
                _ => {
                    let siblings = children(parent);
                    let place = siblings.iter().position(|one| *one == at).unwrap_or(0);
                    beside(place, &siblings).into_iter().collect()
                }
            };
            Ok(found
                .into_iter()
                .map(|one| Val::Element(targets::element_at(page, one)))
                .collect::<Vec<Val>>())
        };
        let page = self.page()?;
        match key {
            "textContent" | "innerText" => Ok(Val::text(targets::text_of(page, &element))),
            "children" => Ok(Val::List(around(page, &|_, _| None)?)),
            "childElementCount" => Ok(Val::number(around(page, &|_, _| None)?.len() as f64)),
            "firstElementChild" | "parentElement" | "parentNode" => {
                Ok(Val::or_null(around(page, &|_, _| None)?.into_iter().next()))
            }
            "lastElementChild" => Ok(Val::or_null(around(page, &|_, _| None)?.pop())),
            "nextElementSibling" => Ok(Val::or_null(
                around(page, &|place, all| all.get(place + 1).copied())?.pop(),
            )),
            "previousElementSibling" => Ok(Val::or_null(
                around(page, &|place, all| Some(all[place.checked_sub(1)?]))?.pop(),
            )),
            "tagName" | "nodeName" => match targets::dom_of(page, &element) {
                Some(at) => Ok(Val::text(page.dom[at].tag.to_uppercase())),
                None => fails("native has no tag for it: the CSS engine didn't draw it"),
            },
            "style" => Ok(Val::Style(element)),
            "dataset" => Ok(Val::Dataset(element)),
            "value" => {
                let node = self.node(&element)?;
                Ok(Val::text(node.value.unwrap_or_default()))
            }
            "checked" => Ok(Val::Json(json!(
                self.node(&element)?.toggled == Some("true")
            ))),
            "disabled" => Ok(Val::Json(json!(self.node(&element)?.disabled))),
            "selectionStart" | "selectionEnd" => {
                let node = self.node(&element)?;
                match node.selection {
                    Some((start, end)) => Ok(Val::number(match key {
                        "selectionStart" => start.min(end),
                        _ => start.max(end),
                    } as f64)),
                    None => fails("native publishes no selection of it"),
                }
            }
            "className" | "id" | "title" => {
                let name = if key == "className" { "class" } else { key };
                Ok(Val::text(
                    self.attribute(&element, name)?.unwrap_or_default(),
                ))
            }
            _ => {
                for kind in ["scroll", "client", "offset"] {
                    if let Some(side) = key.strip_prefix(kind) {
                        let measured = self.size_of(&element, kind, &side.to_lowercase())?;
                        return Ok(Val::number(measured));
                    }
                }
                fails(format!("native knows no {key} of an element"))
            }
        }
    }

    /// `from.method(…given)`.
    fn method(&mut self, from: Val, method: &str, given: Vec<Val>) -> Run<Val> {
        let first = given.first().cloned().unwrap_or(Val::Undefined);
        let yes = |yes: bool| Ok(Val::Json(Value::Bool(yes)));
        match from {
            Val::Element(element) => self.element_method(element, method, first, &given),
            Val::Style(_) | Val::Computed(_) if method == "getPropertyValue" => {
                let inline = matches!(from, Val::Style(_));
                let (Val::Style(element) | Val::Computed(element)) = from else {
                    unreachable!("one of the two");
                };
                self.styled(&element, &first.as_text(), inline)
            }
            Val::Global(name) => self.global(&name, method, given),
            Val::Json(Value::String(text)) => text_method(&text, method, &given),
            Val::Json(Value::Array(list)) => {
                let list = Val::List(list.into_iter().map(Val::Json).collect());
                self.method(list, method, given)
            }
            Val::Pattern { pattern, .. } => {
                let text = first.as_text();
                match method {
                    "test" => yes(pattern.is_match(&text)),
                    "exec" => Ok(captured(&pattern, &text)),
                    _ => fails(format!("native knows no {method} of a pattern")),
                }
            }
            Val::List(list) => {
                let len = list.len();
                let call = |driver: &mut Self, at: usize, one: &Val| {
                    driver.call(&first, vec![one.clone(), Val::number(at as f64)])
                };
                match method {
                    "map" => (list.iter().enumerate())
                        .map(|(at, one)| call(self, at, one))
                        .collect::<Run<_>>()
                        .map(Val::List),
                    "flatMap" => {
                        let mut out = Vec::new();
                        for (at, one) in list.iter().enumerate() {
                            match call(self, at, one)? {
                                Val::List(all) => out.extend(all),
                                Val::Json(Value::Array(all)) => {
                                    out.extend(all.into_iter().map(Val::Json));
                                }
                                one => out.push(one),
                            }
                        }
                        Ok(Val::List(out))
                    }
                    "filter" | "find" | "findIndex" | "some" | "every" => {
                        let mut held = Vec::new();
                        for (at, one) in list.iter().enumerate() {
                            if call(self, at, one)?.truthy() {
                                held.push(at);
                            }
                        }
                        Ok(match method {
                            "filter" => {
                                Val::List(held.into_iter().map(|at| list[at].clone()).collect())
                            }
                            "find" => (held.first()).map_or(Val::Undefined, |at| list[*at].clone()),
                            "findIndex" => Val::number(held.first().map_or(-1., |at| *at as f64)),
                            "some" => Val::Json(json!(!held.is_empty())),
                            _ => Val::Json(json!(held.len() == len)),
                        })
                    }
                    "slice" => {
                        let start = index_of(first.as_number().max(-(len as f64)), len);
                        let end = given
                            .get(1)
                            .map_or(len, |end| index_of(end.as_number(), len));
                        Ok(Val::List(
                            list.get(start..end.max(start)).unwrap_or_default().to_vec(),
                        ))
                    }
                    "at" => {
                        let at = first.as_number();
                        let at = if at < 0. { len as f64 + at } else { at };
                        Ok((at >= 0.)
                            .then(|| list.get(at as usize).cloned())
                            .flatten()
                            .unwrap_or(Val::Undefined))
                    }
                    "join" => {
                        let by = given.first().map_or(",".into(), Val::as_text);
                        let all: Vec<String> = list.iter().map(Val::as_text).collect();
                        Ok(Val::text(all.join(&by)))
                    }
                    "entries" => Ok(Val::List(
                        (list.into_iter().enumerate())
                            .map(|(at, one)| Val::List(vec![Val::number(at as f64), one]))
                            .collect(),
                    )),
                    "includes" | "indexOf" => {
                        let page = self.page()?;
                        let at = list.iter().position(|one| same(page, one, &first));
                        match method {
                            "includes" => yes(at.is_some()),
                            _ => Ok(Val::number(at.map_or(-1., |at| at as f64))),
                        }
                    }
                    _ => fails(format!("native knows no {method} of a list")),
                }
            }
            other => fails(format!("native knows no {method} of {other:?}")),
        }
    }

    fn global(&mut self, name: &str, method: &str, given: Vec<Val>) -> Run<Val> {
        let numbers = || given.iter().map(Val::as_number);
        let first = given.first().cloned().unwrap_or(Val::Undefined);
        match (name, method) {
            ("Array", "from") => {
                let list = Val::List(first.list()?);
                match given.into_iter().nth(1) {
                    Some(each) => self.method(list, "map", vec![each]),
                    None => Ok(list),
                }
            }
            ("Array", "isArray") => Ok(Val::Json(json!(matches!(
                first,
                Val::List(_) | Val::Json(Value::Array(_))
            )))),
            ("Number", "parseFloat") => Ok(Val::number(parse_float(&first.as_text()))),
            ("Math", "max") => Ok(Val::number(numbers().fold(f64::NEG_INFINITY, f64::max))),
            ("Math", "min") => Ok(Val::number(numbers().fold(f64::INFINITY, f64::min))),
            ("Math", "abs") => Ok(Val::number(first.as_number().abs())),
            ("Math", "round") => Ok(Val::number((first.as_number() + 0.5).floor())),
            ("Math", "floor") => Ok(Val::number(first.as_number().floor())),
            ("Math", "ceil") => Ok(Val::number(first.as_number().ceil())),
            _ => fails(format!("native knows no {name}.{method}")),
        }
    }

    fn element_method(
        &mut self,
        element: Element,
        method: &str,
        first: Val,
        given: &[Val],
    ) -> Run<Val> {
        let yes = |yes: bool| Ok(Val::Json(Value::Bool(yes)));
        match method {
            "getAttribute" => Ok(Val::or_null(
                self.attribute(&element, &first.as_text())?.map(Val::text),
            )),
            "hasAttribute" => yes(self.attribute(&element, &first.as_text())?.is_some()),
            "getBoundingClientRect" => match targets::bounds(self.page()?, &element) {
                Some(bounds) => Ok(Val::Rect(bounds)),
                None => Ok(Val::Rect(Bounds::default())),
            },
            "contains" => match &first {
                Val::Element(inner) => {
                    let page = self.page()?;
                    yes(targets::same(page, &element, inner)
                        || targets::holds(page, &element, inner))
                }
                _ => yes(false),
            },
            "querySelector" | "querySelectorAll" => {
                let selector = Selector::read(&first.as_text()).map_err(Stop::Play)?;
                let found = targets::by_selector(self.page()?, &element, &selector);
                let mut found = found.into_iter().map(Val::Element);
                Ok(match method {
                    "querySelector" => Val::or_null(found.next()),
                    _ => Val::List(found.collect()),
                })
            }
            "matches" if first.words() == Some(":focus-visible") => {
                let page = self.page()?;
                yes(targets::focused(page, &element) && page.focus_shows)
            }
            "matches" | "closest" => {
                let selector = Selector::read(&first.as_text()).map_err(Stop::Play)?;
                let page = self.page()?;
                let Some(at) = targets::dom_of(page, &element) else {
                    return fails(
                        "native can't walk the document from it: the CSS engine didn't draw it",
                    );
                };
                if method == "matches" {
                    return yes(selector.matches(&page.dom, at));
                }
                let mut above = Some(at);
                while let Some(at) = above {
                    if selector.matches(&page.dom, at) {
                        return Ok(Val::Element(targets::element_at(page, at)));
                    }
                    above = page.dom[at].parent;
                }
                Ok(Val::Json(Value::Null))
            }
            "elementFromPoint" => {
                let at = |index: usize| px(given.get(index).map_or(0., Val::as_number) as f32);
                let at = point(at(0), at(1));
                Ok(Val::or_null(
                    targets::from_point(self.page()?, at).map(Val::Element),
                ))
            }
            _ => fails(format!("native knows no {method} of an element")),
        }
    }

    /// A target with what it works out itself (`within(card)`) found as it is now.
    fn target_of(&mut self, said: &Value, names: &Names) -> Run<Target> {
        let target = Target::read(said).map_err(|error| Stop::Play(format!("{error:#}")))?;
        self.given(target, names)
    }

    /// `target`, each expression in it worked out.
    pub(super) fn given(&mut self, mut target: Target, names: &Names) -> Run<Target> {
        for inner in target.inside() {
            let taken = std::mem::replace(inner, Target::nothing());
            *inner = self.given(taken, names)?;
        }
        if let Some(said) = target.expression() {
            let found = match self.work(&said, names)? {
                Val::Element(element) => Found::One(Some(element)),
                value if value.nothing() => Found::One(None),
                list => Found::Many(
                    (list.list()?.into_iter())
                        .map(|one| match one {
                            Val::Element(element) => Ok(element),
                            other => fails(format!("not an element: {other:?}")),
                        })
                        .collect::<Run<_>>()?,
                ),
            };
            target.found(found);
        }
        Ok(target)
    }

    /// `expect(…)[to](…args)` of what the play works out: `None` where it holds, else why not.
    pub(super) fn expects(&mut self, step: &Value) -> Run<Option<String>> {
        let not = step["not"] == Value::Bool(true);
        let to = step["to"].as_str().unwrap_or_default();
        let names = self.names.clone();
        let worked = self.work(&step["expect"], &names).and_then(|is| {
            let args = self.each(&step["args"], &names)?;
            Ok((is, args))
        });
        let (is, args) = match worked {
            Ok(worked) => worked,
            Err(Stop::Play(why)) => return Ok(Some(why)),
            Err(capture) => return Err(capture),
        };
        let want = args.first().cloned().unwrap_or(Val::Undefined);
        let holds = match to {
            "toBe" => same(self.page()?, &is, &want) || values_equal(&want, &is, true),
            "toEqual" | "toStrictEqual" => {
                same(self.page()?, &is, &want) || values_equal(&want, &is, false)
            }
            "toBeNull" => matches!(is, Val::Json(Value::Null)),
            "toBeUndefined" => matches!(is, Val::Undefined),
            "toBeDefined" => !matches!(is, Val::Undefined),
            "toBeTruthy" => is.truthy(),
            "toBeFalsy" => !is.truthy(),
            "toContain" => match is.words() {
                Some(text) => text.contains(&want.as_text()),
                None => {
                    let list = is.clone().list()?;
                    let page = self.page()?;
                    list.iter().any(|one| same(page, one, &want))
                }
            },
            "toMatch" => match &want {
                Val::Pattern { pattern, .. } => pattern.is_match(&is.as_text()),
                want => is.as_text().contains(&want.as_text()),
            },
            "toHaveLength" => {
                let len = self.member(is.clone(), "length")?;
                len.as_number() == want.as_number()
            }
            "toBeGreaterThan" => is.as_number() > want.as_number(),
            "toBeGreaterThanOrEqual" => is.as_number() >= want.as_number(),
            "toBeLessThan" => is.as_number() < want.as_number(),
            "toBeLessThanOrEqual" => is.as_number() <= want.as_number(),
            "toBeCloseTo" => {
                let digits = args.get(1).map_or(2., Val::as_number);
                (is.as_number() - want.as_number()).abs() < 10f64.powf(-digits) / 2.
            }
            other => return Ok(Some(format!("native has no {other}"))),
        };
        Ok((holds == not).then(|| {
            let not = if not { "not " } else { "" };
            format!("{} isn't {not}{to} {}", is.said(), want.said())
        }))
    }
}

/// expect's equality of what isn't an element: `toBe`'s of a list or an object is of the very one, which only words and
/// numbers are here.
fn values_equal(want: &Val, is: &Val, strictly: bool) -> bool {
    let plain = |value: &Val| {
        matches!(value, Val::Json(value) if !value.is_array() && !value.is_object())
            || matches!(value, Val::Undefined)
    };
    if strictly && !(plain(want) && plain(is)) {
        return false;
    }
    values::equals(&want.json(), &is.json())
}

/// A value written in the script, with the data's placeholders (`$undefined`, `$regexp`).
fn literal(said: &Value) -> Run<Val> {
    let Some(object) = said.as_object() else {
        return Ok(Val::Json(said.clone()));
    };
    if object.contains_key("$undefined") {
        return Ok(Val::Undefined);
    }
    if let Some(source) = object.get("$regexp").and_then(Value::as_str) {
        let flags = object
            .get("flags")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let pattern =
            pattern_of(source, flags).map_err(|error| Stop::Play(format!("{error:#}")))?;
        return Ok(Val::Pattern {
            pattern,
            global: flags.contains('g'),
        });
    }
    Ok(Val::Json(said.clone()))
}

/// Binds what a pattern names: a name, a list's parts by their places, an object's by their keys.
fn bind(pattern: &Value, value: Val, names: &Names) -> Run<()> {
    if let Some(name) = pattern.as_str() {
        names.set(name, value);
        return Ok(());
    }
    if let Some(parts) = pattern.get("list").and_then(Value::as_array) {
        let mut all = value.list()?.into_iter();
        for part in parts {
            let one = all.next().unwrap_or(Val::Undefined);
            if !part.is_null() {
                bind(part, one, names)?;
            }
        }
        return Ok(());
    }
    if let (Some(parts), Val::Object(entries)) = (pattern.get("parts"), value) {
        for part in parts.as_array().into_iter().flatten() {
            let one = (entries.iter())
                .find(|(name, _)| Some(name.as_str()) == part[0].as_str())
                .map_or(Val::Undefined, |(_, value)| value.clone());
            bind(&part[1], one, names)?;
        }
        return Ok(());
    }
    fails(format!("a pattern native can't bind: {pattern}"))
}

/// `pattern.exec(text)`: what it found and its groups, or null.
fn captured(pattern: &Regex, text: &str) -> Val {
    match pattern.captures(text) {
        None => Val::Json(Value::Null),
        Some(groups) => Val::List(
            groups
                .iter()
                .map(|group| group.map_or(Val::Undefined, |group| Val::text(group.as_str())))
                .collect(),
        ),
    }
}

fn text_method(text: &str, method: &str, given: &[Val]) -> Run<Val> {
    let first = given.first().cloned().unwrap_or(Val::Undefined);
    let said = first.as_text();
    let yes = |yes: bool| Ok(Val::Json(Value::Bool(yes)));
    match method {
        "trim" => Ok(Val::text(text.trim())),
        "trimStart" => Ok(Val::text(text.trim_start())),
        "trimEnd" => Ok(Val::text(text.trim_end())),
        "toLowerCase" => Ok(Val::text(text.to_lowercase())),
        "toUpperCase" => Ok(Val::text(text.to_uppercase())),
        "startsWith" => yes(text.starts_with(&said)),
        "endsWith" => yes(text.ends_with(&said)),
        "includes" => yes(text.contains(&said)),
        "split" => Ok(Val::List(text.split(&said).map(Val::text).collect())),
        "slice" => {
            let chars: Vec<char> = text.chars().collect();
            let start = index_of(first.as_number(), chars.len());
            let end =
                (given.get(1)).map_or(chars.len(), |end| index_of(end.as_number(), chars.len()));
            Ok(Val::text(
                chars[start..end.max(start)].iter().collect::<String>(),
            ))
        }
        "replace" | "replaceAll" => {
            let by = given.get(1).map(Val::as_text).unwrap_or_default();
            Ok(Val::text(match &first {
                Val::Pattern { pattern, global } => {
                    let by = replacement(&by);
                    match global {
                        true => pattern.replace_all(text, by.as_str()).into_owned(),
                        false => pattern.replace(text, by.as_str()).into_owned(),
                    }
                }
                _ if method == "replaceAll" => text.replace(&said, &by),
                _ => text.replacen(&said, &by, 1),
            }))
        }
        "match" => match &first {
            Val::Pattern {
                pattern,
                global: true,
            } => {
                let found: Vec<Val> = pattern
                    .find_iter(text)
                    .map(|one| Val::text(one.as_str()))
                    .collect();
                Ok(match found.is_empty() {
                    true => Val::Json(Value::Null),
                    false => Val::List(found),
                })
            }
            Val::Pattern { pattern, .. } => Ok(captured(pattern, text)),
            _ => fails("native matches a text by a pattern alone"),
        },
        "normalize" => Ok(Val::text(collapse(text))),
        _ => fails(format!("native knows no {method} of a text")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parseFloat` reads the number a text starts with, and a replacement's groups are JavaScript's.
    #[test]
    fn texts_are_read_as_javascript_reads_them() {
        assert_eq!(parse_float("12.5px"), 12.5);
        assert_eq!(parse_float("-3"), -3.);
        assert!(parse_float("none").is_nan());
        assert_eq!(kebab("textOverflow"), "text-overflow");
        let (from, to) = (
            Val::Pattern {
                pattern: Regex::new(r"(\d+) MB.*$").unwrap(),
                global: false,
            },
            Val::text("$1"),
        );
        let Ok(replaced) = text_method("OpenCode 40 MB more", "replace", &[from, to]) else {
            panic!("a text is replaced");
        };
        assert_eq!(replaced.as_text(), "OpenCode 40");
        let Ok(sliced) = text_method("abc", "slice", &[Val::number(-2.)]) else {
            panic!("a text is sliced");
        };
        assert_eq!(sliced.as_text(), "bc");
    }

    /// Nothing is falsy, and a whole number reads as JavaScript writes it.
    #[test]
    fn values_hold_as_javascripts_do() {
        assert!(!Val::Undefined.truthy() && !Val::text("").truthy() && !Val::number(0.).truthy());
        assert!(Val::text("0").truthy() && Val::List(Vec::new()).truthy());
        assert_eq!(Val::number(3.).as_text(), "3");
        assert_eq!(
            Val::List(vec![Val::text("a"), Val::Undefined]).as_text(),
            "a,"
        );
        assert!(values_equal(
            &Val::Json(json!(["a", { "$stringContaining": "b" }])),
            &Val::List(vec![Val::text("a"), Val::text("abc")]),
            false
        ));
        assert!(!values_equal(
            &Val::List(Vec::new()),
            &Val::List(Vec::new()),
            true
        ));
    }
}
