//! Checks as storybook/test's `expect` makes them (`data/README.md`, "Checks"), of what a frame published: a node's
//! states and what it says, a block of text's words, focus, boxes and measures; and `called`, of the calls the
//! story's mock handlers recorded.

use gpui_kit::{Bounds, Pixels};
use serde_json::Value;

use super::{
    actions::Mock,
    driver::{Driver, Run, Stop, fails},
    host::Host,
    page::{Node, Page},
    script::{Assert, BoxOf, By, Called, Check, Kept, Measure, Target, collapse},
    targets::{self, Element, Found},
    values,
};

/// What a `called` step is told of its mock's calls.
pub(super) enum Told {
    Holds,
    /// The gallery can't read the mock's calls, or can't tell them from another's.
    Unread,
    Fails(String),
}

impl<H: Host> Driver<'_, H> {
    /// A check: `None` where it holds, else why not. Finding its target is part of it, as `expect(getBy…())` is.
    pub(super) fn check(&mut self, check: &Check) -> Run<Option<String>> {
        match self.checking(check) {
            Ok(()) => Ok(None),
            Err(Stop::Play(why)) => Ok(Some(why)),
            Err(capture) => Err(capture),
        }
    }

    fn checking(&mut self, check: &Check) -> Run<()> {
        let not = check.not;
        // Where a matcher holds, or not where `not` turns it round.
        let holds = |holds: bool, why: &str| -> Run<()> {
            match holds != not {
                true => Ok(()),
                false if not => fails(format!("it does, and shouldn't: {why}")),
                false => fails(why.to_owned()),
            }
        };
        let target = || {
            check
                .target
                .clone()
                .ok_or_else(|| Stop::Play("a check with no target".into()))
        };
        match &check.what {
            Assert::Present => {
                let element = self.one(&target()?)?;
                holds(targets::connected(self.page()?, &element), "it isn't there")
            }
            Assert::Absent => {
                let target = target()?;
                let there = match &target.by {
                    By::Ref(_) | By::Focused | By::Root => {
                        match self.query(&target, true)?.map_err(Stop::Play)? {
                            Found::One(one) => {
                                let page = self.page()?;
                                one.is_some_and(|element| targets::connected(page, &element))
                            }
                            Found::Many(list) => !list.is_empty(),
                        }
                    }
                    _ => {
                        // `queryBy…` finding none: every match counted, as `queryAllBy…` would.
                        let mut all = target.clone();
                        all.all = true;
                        all.index = None;
                        match self.query(&all, true)?.map_err(Stop::Play)? {
                            Found::Many(list) if list.len() > 1 => {
                                return fails(format!("{} found", list.len()));
                            }
                            Found::Many(list) => !list.is_empty(),
                            Found::One(one) => one.is_some(),
                        }
                    }
                };
                match there {
                    true => fails("it is there"),
                    false => Ok(()),
                }
            }
            Assert::Visible => {
                let element = self.one(&target()?)?;
                holds(visible(self.page()?, &element), "it isn't visible")
            }
            Assert::Focused => {
                let element = self.one(&target()?)?;
                let page = self.page()?;
                let focused = match &element {
                    // A focused container's active descendant is what a screen reader says has focus.
                    Element::Node(id) => page.focus == Some(*id) || page.active == Some(*id),
                    Element::Body => page.focus.is_none(),
                    // One with no role has no node to say so: the component says it has it.
                    Element::Dom(_) => {
                        targets::attribute(page, &element, "data-has-focus").is_some()
                    }
                    _ => false,
                };
                holds(focused, &format!("focus is on {}", focus_said(page)))
            }
            Assert::Disabled => {
                let node = self.node_of(&target()?)?;
                holds(node.disabled, "it isn't disabled")
            }
            Assert::Checked | Assert::Mixed => {
                let node = self.node_of(&target()?)?;
                let checkable = matches!(
                    node.role,
                    Some("checkbox" | "radio" | "switch" | "menuitemcheckbox" | "menuitemradio")
                );
                if !checkable {
                    return fails(format!(
                        "only a checkbox, a radio or a switch is checked, and it is a {}",
                        node.role.unwrap_or("part with no role")
                    ));
                }
                let want = match check.what {
                    Assert::Checked => "true",
                    _ => "mixed",
                };
                holds(
                    node.toggled == Some(want),
                    &format!("it is {}", node.toggled.unwrap_or("not checkable")),
                )
            }
            Assert::Required => {
                let node = self.node_of(&target()?)?;
                holds(node.required, "it isn't required")
            }
            Assert::Invalid => {
                let node = self.node_of(&target()?)?;
                holds(node.invalid, "it isn't invalid")
            }
            Assert::Empty => {
                let element = self.one(&target()?)?;
                let page = self.page()?;
                let empty = match element {
                    Element::Node(id) => {
                        page.text_of(id).is_empty() && page.within(id).nth(1).is_none()
                    }
                    _ => false,
                };
                holds(empty, "it holds something")
            }
            Assert::Text {
                text,
                equals,
                times,
            } => {
                let element = self.one(&target()?)?;
                let content = targets::text_of(self.page()?, &element);
                if let (Some(text), Some(times)) = (text, times) {
                    let found = text.times_in(&content);
                    return holds(
                        found == *times,
                        &format!("it is found {found} times in “{content}”"),
                    );
                }
                match (text, equals) {
                    (_, Some(exactly)) => holds(
                        collapse(&content) == collapse(exactly),
                        &format!("its text is “{content}”"),
                    ),
                    (Some(text), None) => {
                        holds(text.found_in(&content), &format!("its text is “{content}”"))
                    }
                    (None, None) => holds(!content.trim().is_empty(), "it has no text"),
                }
            }
            Assert::Style {
                property,
                value,
                inline,
            } => {
                let element = self.one(&target()?)?;
                let page = self.page()?;
                let Some(at) = targets::dom_of(page, &element) else {
                    return fails("native has no style for it: the CSS engine didn't draw it");
                };
                let dom = &page.dom[at];
                let kept = if *inline { &dom.style } else { &dom.computed };
                let has = kept
                    .iter()
                    .find(|(name, _)| name.as_ref() == property)
                    .map(|(_, value)| value.trim().to_owned());
                // Inline, a property not set reads as nothing (`''`); computed, one not kept can't be checked.
                let has = match (has, inline) {
                    (Some(has), _) => has,
                    (None, true) => String::new(),
                    (None, false) => {
                        return fails(format!("native keeps no computed {property}"));
                    }
                };
                holds(has == *value, &format!("its {property} is “{has}”"))
            }
            Assert::Attribute { name, value } => {
                // An element found by a selector has its attributes as the CSS engine drew it with.
                if let Element::Dom(at) = self.one(&target()?)? {
                    let page = self.page()?;
                    let has = targets::dom_index(page, &at).and_then(|index| {
                        let element = &page.dom[index];
                        match name.as_str() {
                            "class" => Some(
                                element
                                    .classes
                                    .iter()
                                    .map(|class| class.as_ref())
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            ),
                            _ => element
                                .attrs
                                .iter()
                                .find(|(attr, _)| attr.as_ref() == name)
                                .map(|(_, value)| value.to_string()),
                        }
                    });
                    return match value {
                        None => holds(has.is_some(), &format!("it has no {name}")),
                        Some(value) => holds(
                            has.as_deref().is_some_and(|has| value.matches(has)),
                            &format!("its {name} is {}", has.as_deref().unwrap_or("not set")),
                        ),
                    };
                }
                // One the CSS engine drew it with is read whatever it is (an `img`'s `src`, a `data-*`); of the rest,
                // only what a node publishes.
                let node = self.node_of(&target()?)?;
                let has = node.attribute(name);
                if has.is_none() && !Node::publishes(name) {
                    return fails(format!("native publishes no {name} attribute"));
                }
                match value {
                    None => holds(has.is_some(), &format!("it has no {name}")),
                    Some(value) => holds(
                        has.as_deref().is_some_and(|has| value.matches(has)),
                        &format!("its {name} is {}", has.as_deref().unwrap_or("not set")),
                    ),
                }
            }
            Assert::ValueOf(other) => {
                let want = self.node_of(other)?.value.clone().unwrap_or_default();
                let value = self.node_of(&target()?)?.value.clone().unwrap_or_default();
                holds(
                    value == want,
                    &format!("its value is “{value}”, not “{want}”"),
                )
            }
            Assert::Value(want) => {
                let node = self.node_of(&target()?)?;
                let value = node.value.clone().unwrap_or_default();
                let is = match want {
                    Value::String(want) => &value == want,
                    Value::Number(want) => value.trim().parse::<f64>().ok() == want.as_f64(),
                    Value::Null => value.is_empty(),
                    _ => return fails("a value native can't compare (several of a select's)"),
                };
                holds(is, &format!("its value is “{value}”"))
            }
            Assert::DisplayValue(texts) => {
                let node = self.node_of(&target()?)?;
                let value = node.value.clone().unwrap_or_default();
                holds(
                    texts.iter().any(|text| text.matches(&value)),
                    &format!("it shows “{value}”"),
                )
            }
            Assert::Name(text) | Assert::Description(text) => {
                let element = self.one(&target()?)?;
                let page = self.page()?;
                let said = match (&element, &check.what) {
                    (Element::Node(id), Assert::Name(_)) => {
                        page.node(*id).map(|node| node.name.clone())
                    }
                    (Element::Node(id), _) => page.node(*id).map(|node| node.description.clone()),
                    _ => Some(String::new()),
                }
                .unwrap_or_default();
                match text {
                    Some(text) => holds(text.matches(&said), &format!("it says “{said}”")),
                    None => holds(!said.is_empty(), "it says nothing"),
                }
            }
            Assert::Count { count, min, max } => {
                // The children of an element that may not be there: none (`floats?.childElementCount ?? 0`).
                let found = match self.find(&target()?, true)? {
                    Found::Many(list) => list.len(),
                    Found::One(None) => 0,
                    Found::One(Some(_)) => return fails("one element, not a list"),
                };
                let is = count.is_none_or(|count| found == count)
                    && min.is_none_or(|min| found >= min)
                    && max.is_none_or(|max| found <= max);
                holds(is, &format!("{found} found"))
            }
            Assert::Attributes { name, values } => {
                let found = self.many(&target()?)?;
                let page = self.page()?;
                let has: Vec<Value> = found
                    .iter()
                    .map(|one| {
                        targets::attribute(page, one, name).map_or(Value::Null, Value::String)
                    })
                    .collect();
                let has = Value::Array(has);
                holds(
                    values::equals(values, &has),
                    &format!("their {name} are {has}"),
                )
            }
            Assert::Texts(want) => {
                let found = self.many(&target()?)?;
                let page = self.page()?;
                let texts: Vec<Value> = found
                    .iter()
                    .map(|element| Value::String(collapse(&targets::text_of(page, element))))
                    .collect();
                let want = match want {
                    Value::Array(want) => Value::Array(
                        want.iter()
                            .map(|text| match text {
                                Value::String(text) => Value::String(collapse(text)),
                                other => other.clone(),
                            })
                            .collect(),
                    ),
                    other => other.clone(),
                };
                holds(
                    values::equals(&want, &Value::Array(texts.clone())),
                    &format!("they say {}", Value::Array(texts)),
                )
            }
            Assert::FocusWithin => {
                let element = self.one(&target()?)?;
                let page = self.page()?;
                let within = page
                    .focus
                    .is_some_and(|focus| targets::holds(page, &element, &Element::Node(focus)));
                holds(within, &format!("focus is on {}", focus_said(page)))
            }
            Assert::Same(other) => {
                let element = self.one(&target()?)?;
                let other = self.one(other)?;
                holds(element == other, "it is another element")
            }
            Assert::Contains(other) => {
                let element = self.one(&target()?)?;
                let other = self.one(other)?;
                holds(
                    targets::holds(self.page()?, &element, &other),
                    "it doesn't hold it",
                )
            }
            Assert::Role(role) => {
                let element = self.one(&target()?)?;
                let page = self.page()?;
                let is = match element {
                    Element::Node(id) => {
                        page.node(id).and_then(|node| node.role).unwrap_or_default()
                    }
                    _ => "",
                };
                holds(
                    is == role,
                    &format!("its role is {}", if is.is_empty() { "none" } else { is }),
                )
            }
            Assert::Before(other) => {
                let element = self.one(&target()?)?;
                let other = self.one(other)?;
                let page = self.page()?;
                let before = targets::order(page, &element) < targets::order(page, &other);
                holds(before, "it comes after")
            }
            Assert::Measure {
                left,
                is,
                right,
                digits,
            } => {
                let (left, right) = (self.measure(left)?, self.measure(right)?);
                let compared = match is.as_str() {
                    "==" => left == right,
                    ">" => left > right,
                    ">=" => left >= right,
                    "<" => left < right,
                    "<=" => left <= right,
                    "≈" => (left - right).abs() < 10f64.powi(-digits) / 2.,
                    other => return fails(format!("there is no comparison {other}")),
                };
                holds(compared, &format!("{left} {is} {right} doesn't hold"))
            }
        }
    }

    /// The node a target finds: a check of a state is of a node of the tree.
    fn node_of(&mut self, target: &Target) -> Run<Node> {
        match self.one(target)? {
            Element::Node(id) => match self.page()?.node(id) {
                Some(node) => Ok(node.clone()),
                None => fails("it isn't there"),
            },
            Element::Text(_) => fails("words alone have no states: no part of the tree holds them"),
            Element::Root | Element::Body => fails("the page itself has no states"),
            Element::Dom(_) => fails(
                "an element found by a selector has no node of the tree: only its attributes are read",
            ),
        }
    }

    /// Whether a mock handler was called as a `called` step says. One read among other functions' calls (`Among`) is
    /// answered only where every way of telling whose call was whose answers alike, and is unread otherwise.
    pub(super) fn called(&mut self, called: &Called) -> Run<Told> {
        let path = &called.spy.path;
        let (name, among) = match self.mock(&called.spy) {
            Mock::Own(name) => (name, false),
            Mock::Among(name) => (name, true),
            Mock::Unreached => return Ok(Told::Unread),
            Mock::Missing => return Ok(Told::Fails(format!("the story has no mock {path}"))),
        };
        let forgotten = self.cleared.get(&name).copied().unwrap_or(0);
        let calls: Vec<Vec<Value>> = self
            .drawing
            .calls
            .of(&name)
            .into_iter()
            .skip(forgotten)
            .map(|call| call.args)
            .collect();
        let made = |calls: &[Vec<Value>]| {
            calls
                .iter()
                .map(|args| Value::Array(args.clone()).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (holds, why) = match (&called.with, called.nth, called.times) {
            // Its own calls are some of these: none of them so, none of its own; any, and it can't be told.
            (Some(with), _, _) if among => (
                match calls.iter().any(|args| values::arguments(with, args)) {
                    true => None,
                    false => Some(false),
                },
                format!("the calls of every {name} were [{}]", made(&calls)),
            ),
            (None, _, Some(times)) if among => (
                match calls.len() {
                    0 if times == 0 => Some(true),
                    made if made < times => Some(false),
                    _ => None,
                },
                format!("every {name} together was called {} times", calls.len()),
            ),
            (None, _, None) if among => (
                match calls.is_empty() {
                    true => Some(false),
                    false => None,
                },
                format!("no {name} was called"),
            ),
            (Some(with), _, _) if called.last => (
                Some(
                    calls
                        .last()
                        .is_some_and(|args| values::arguments(with, args)),
                ),
                format!(
                    "its last call was {}",
                    made(&calls[calls.len().saturating_sub(1)..])
                ),
            ),
            (Some(with), Some(nth), _) => (
                Some(
                    calls
                        .get(nth.saturating_sub(1))
                        .is_some_and(|args| values::arguments(with, args)),
                ),
                format!("its calls were {}", made(&calls)),
            ),
            (Some(with), None, _) => (
                Some(calls.iter().any(|args| values::arguments(with, args))),
                format!("its calls were [{}]", made(&calls)),
            ),
            (None, _, Some(times)) => (
                Some(calls.len() == times),
                format!("it was called {} times", calls.len()),
            ),
            (None, _, None) => (Some(!calls.is_empty()), "it wasn't called".into()),
        };
        Ok(match holds {
            None => Told::Unread,
            Some(holds) if holds != called.not => Told::Holds,
            Some(_) if called.not => Told::Fails(format!("{path} was called so: {why}")),
            Some(_) => Told::Fails(format!("{path}: {why}")),
        })
    }

    /// A number a play measures, now.
    pub(super) fn measure(&mut self, measure: &Measure) -> Run<f64> {
        match measure {
            Measure::Number(number) => Ok(*number),
            Measure::Kept(name) => match self.numbers.get(name) {
                Some(number) => Ok(*number),
                None => fails(format!("no measure was kept as {name}")),
            },
            Measure::Box { side, of } => {
                let bounds = match of {
                    BoxOf::Kept(name) => match self.boxes.get(name) {
                        Some(bounds) => *bounds,
                        None => return fails(format!("no box was kept as {name}")),
                    },
                    BoxOf::Target(target) => self.bounds_of(target)?,
                };
                side_of(bounds, side)
            }
            Measure::Element { kind, side, of } => {
                let element = self.one(of)?;
                let page = self.page()?;
                let Some(bounds) = targets::bounds(page, &element) else {
                    return fails("it isn't there");
                };
                match (kind.as_str(), side.as_str()) {
                    // An element's offset and client sizes are whole pixels of its box; native draws no scrollbar
                    // into it.
                    ("offset" | "client", "width") => {
                        Ok(f32::from(bounds.size.width).round() as f64)
                    }
                    ("offset" | "client", "height") => {
                        Ok(f32::from(bounds.size.height).round() as f64)
                    }
                    // How far what it holds runs, from its own top left: its box, or past it where what it holds
                    // runs on (a scroller's content, laid out whole and moved by its scroll).
                    ("scroll", "width" | "height") => {
                        let runs = targets::extent(page, &element).unwrap_or(bounds);
                        let size = match side.as_str() {
                            "width" => runs.right().max(bounds.right()) - bounds.left(),
                            _ => runs.bottom().max(bounds.bottom()) - bounds.top(),
                        };
                        Ok(f32::from(size).round() as f64)
                    }
                    // How far the play scrolled it; a part it didn't scroll is at its start.
                    ("scroll", "top" | "left") => {
                        let scrolled = (self.scrolled.get(&format!("{element:?}")).copied())
                            .unwrap_or_default();
                        Ok(f64::from(if side == "top" {
                            scrolled.0
                        } else {
                            scrolled.1
                        }))
                    }
                    _ => fails(format!("native publishes no {kind} {side} of a part")),
                }
            }
            Measure::Op { op, of } => {
                let of = of
                    .iter()
                    .map(|one| self.measure(one))
                    .collect::<Run<Vec<f64>>>()?;
                let (a, b) = (
                    of.first().copied().unwrap_or(0.),
                    of.get(1).copied().unwrap_or(0.),
                );
                Ok(match op.as_str() {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" => a / b,
                    "abs" => a.abs(),
                    // JavaScript's Math.round rounds a half up.
                    "round" => (a + 0.5).floor(),
                    "floor" => a.floor(),
                    "ceil" => a.ceil(),
                    "min" => of.iter().copied().fold(f64::INFINITY, f64::min),
                    "max" => of.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    other => return fails(format!("there is no measure {other}")),
                })
            }
        }
    }

    /// A measure kept, as the play's `const` keeps it: the number, or the whole box, as it is now.
    pub(super) fn keep_measure(&mut self, kept: &Kept, name: &str) -> Run<()> {
        match kept {
            Kept::Rect(target) => {
                let bounds = self.bounds_of(target)?;
                self.boxes.insert(name.to_owned(), bounds);
            }
            Kept::Number(measure) => {
                let number = self.measure(measure)?;
                self.numbers.insert(name.to_owned(), number);
            }
        }
        Ok(())
    }

    pub(super) fn bounds_of(&mut self, target: &Target) -> Run<Bounds<Pixels>> {
        let element = self.one(target)?;
        match targets::bounds(self.page()?, &element) {
            Some(bounds) => Ok(bounds),
            None => fails("it isn't there"),
        }
    }
}

/// An edge or size of a box, as `getBoundingClientRect` names it.
fn side_of(bounds: Bounds<Pixels>, side: &str) -> Run<f64> {
    let value = match side {
        "top" | "y" => bounds.top(),
        "left" | "x" => bounds.left(),
        "bottom" => bounds.bottom(),
        "right" => bounds.right(),
        "width" => bounds.size.width,
        "height" => bounds.size.height,
        other => return fails(format!("a box has no {other}")),
    };
    Ok(f32::from(value) as f64)
}

/// Whether an element shows, as jest-dom's `toBeVisible` reads it: there, and not wholly transparent. Words are
/// transparent where they were painted so; a part holding words, where all of them were.
fn visible(page: &Page, element: &Element) -> bool {
    match element {
        Element::Node(id) => {
            let Some(node) = page.node(*id) else {
                return false;
            };
            let mut words = page.blocks.iter().filter(|block| {
                block.layer == node.layer
                    && block.lines.start >= node.lines.start
                    && block.lines.end <= node.lines.end
            });
            let mut any = false;
            let shows = words.any(|block| {
                any = true;
                block.opacity > 0.
            });
            shows || !any
        }
        Element::Text(at) => targets::block(page, at).is_some_and(|block| block.opacity > 0.),
        Element::Root | Element::Body => true,
        Element::Dom(at) => targets::dom_index(page, at).is_some_and(|index| {
            let element = &page.dom[index];
            element.visible && !element.bounds.is_empty()
        }),
    }
}

/// Where focus is, as a failure says it.
fn focus_said(page: &Page) -> String {
    match page.focus.and_then(|id| page.node(id)) {
        Some(node) => format!(
            "{} “{}”",
            node.role.unwrap_or("a part with no role"),
            node.name
        ),
        None => "nothing".into(),
    }
}
