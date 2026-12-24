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
                let shows = |driver: &mut Self| -> Run<bool> {
                    let element = driver.one(&target()?)?;
                    let begun = driver.begun;
                    let page = driver.page()?;
                    Ok(visible(page, &element) || !begun && coming_in(page, &element))
                };
                let shown = shows(self)? && {
                    self.draw_now()?;
                    shows(self)?
                };
                holds(shown, "it isn't visible")
            }
            Assert::Focused => {
                let element = self.one(&target()?)?;
                let page = self.page()?;
                let focused = targets::focused(page, &element);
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
                let element = self.one(&target()?)?;
                let has = self.attribute(&element, name)?;
                match value {
                    None => holds(has.is_some(), &format!("it has no {name}")),
                    Some(value) => holds(
                        has.as_deref().is_some_and(|has| value.matches(has)),
                        &format!("its {name} is {}", has.as_deref().unwrap_or("not set")),
                    ),
                }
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
            Assert::Texts(want) => {
                let found = self.many(&target()?)?;
                let page = self.page()?;
                // Of what the CSS engine didn't draw, whether a space or the layout's gap sets two words apart is a
                // guess: read without any, on both sides.
                let guessed = (found.iter()).any(|one| targets::dom_of(page, one).is_none());
                let read = |text: &str| match guessed {
                    true => text.split_whitespace().collect(),
                    false => collapse(text),
                };
                let texts: Vec<Value> = found
                    .iter()
                    .map(|element| Value::String(read(&targets::text_of(page, element))))
                    .collect();
                let want = match want {
                    Value::Array(want) => Value::Array(
                        want.iter()
                            .map(|text| match text {
                                Value::String(text) => Value::String(read(text)),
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
                holds(
                    targets::same(self.page()?, &element, &other),
                    "it is another element",
                )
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
                let is = match &element {
                    Element::Node(id) => {
                        (page.node(*id).and_then(|node| node.role)).unwrap_or_default()
                    }
                    // Words, or an element of the engine's: by the role it is given, or its tag's.
                    _ => targets::dom_of(page, &element).map_or("", |at| {
                        let dom = &page.dom[at];
                        let given = dom.attrs.iter().find(|(name, _)| name.as_ref() == "role");
                        given.map_or_else(|| role_of_tag(&dom.tag), |(_, role)| role.as_ref())
                    }),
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

    /// An element's attribute now, `None` where it has none: as the CSS engine drew it with, whatever it is (an `img`'s
    /// `src`, a `data-*`, its classes by their modules' names), or as its node publishes it. One neither can say stops
    /// the play, saying so.
    pub(super) fn attribute(&mut self, element: &Element, name: &str) -> Run<Option<String>> {
        let page = self.page()?;
        let drawn = targets::dom_of(page, element);
        if let Some(at) = drawn {
            let dom = &page.dom[at];
            if name == "class" {
                let classes: Vec<&str> = dom.classes.iter().map(AsRef::as_ref).collect();
                return Ok(Some(classes.join(" ")));
            }
            if let Some((_, value)) = dom.attrs.iter().find(|(attr, _)| attr.as_ref() == name) {
                return Ok(Some(value.to_string()));
            }
        }
        let id = match element {
            Element::Node(id) => Some(*id),
            _ => drawn.and_then(|at| page.dom[at].node),
        };
        match id.and_then(|id| page.node(id)) {
            // Native has no ids of its own to write: a part is known by its node's.
            Some(node) if name == "id" && node.attribute(name).is_none() => {
                Ok(Some(format!("node-{}", node.id)))
            }
            // The option the keys are on, which native says by its selection alone.
            Some(node) if name == "aria-activedescendant" => Ok((page.nodes.iter())
                .find(|one| {
                    one.role == Some("option")
                        && one.layer == node.layer
                        && one.selected == Some(true)
                })
                .map(|one| format!("node-{}", one.id))),
            Some(node) => match node.attribute(name) {
                None if drawn.is_none() && !Node::publishes(name) => {
                    fails(format!("native publishes no {name} attribute"))
                }
                has => Ok(has),
            },
            None if drawn.is_some() => Ok(None),
            None => fails("native can't read its attributes: the CSS engine didn't draw it"),
        }
    }

    /// The node a target finds: a check of a state is of a node of the tree.
    fn node_of(&mut self, target: &Target) -> Run<Node> {
        let element = self.one(target)?;
        self.node(&element)
    }

    /// The node of the tree an element is.
    pub(super) fn node(&mut self, element: &Element) -> Run<Node> {
        let page = self.page()?;
        let own = match element {
            Element::Dom(_) => targets::dom_of(page, element)
                .and_then(|at| page.dom[at].node)
                .map(Element::Node),
            _ => None,
        };
        match own.unwrap_or_else(|| element.clone()) {
            Element::Node(id) => match page.node(id) {
                Some(node) => Ok(node.clone()),
                None => fails("it isn't there"),
            },
            Element::Text(_) => fails("words alone have no states: no part of the tree holds them"),
            Element::Root | Element::Body => fails("the page itself has no states"),
            Element::Dom(_) => fails("it is no node of the tree: only its attributes are read"),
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
                self.size_of(&element, kind, side)
            }
            Measure::Js(said) => {
                let names = self.names.clone();
                Ok(self.work(said, &names)?.as_number())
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

    /// An element's scroll, client or offset size, or how far it has scrolled.
    pub(super) fn size_of(&mut self, element: &Element, kind: &str, side: &str) -> Run<f64> {
        let page = self.page()?;
        let Some(bounds) = targets::bounds(page, element) else {
            return fails("it isn't there");
        };
        let kept = targets::dom_of(page, element)
            .and_then(|at| page.dom[at].interactive.clone())
            .filter(|kept| kept.scroll.is_some());
        match (kind, side) {
            // What it holds, as it was laid out in it, where it scrolls.
            ("scroll", "width" | "height") if kept.is_some() => {
                let content = targets::dom_of(page, element)
                    .and_then(|at| targets::content_of(page, at))
                    .unwrap_or_default();
                let size = match side {
                    "width" => content.width.max(bounds.size.width),
                    _ => content.height.max(bounds.size.height),
                };
                Ok(f32::from(size).round() as f64)
            }
            ("scroll", "top" | "left") if kept.is_some() => {
                let at = kept
                    .and_then(|kept| kept.scroll)
                    .map(|scroll| *scroll.borrow())
                    .unwrap_or_default();
                let far = -f32::from(if side == "top" { at.y } else { at.x });
                Ok(f64::from(far.max(0.)))
            }
            // An element's offset and client sizes are whole pixels of its box; native draws no scrollbar
            // into it.
            ("offset" | "client", "width") => Ok(f32::from(bounds.size.width).round() as f64),
            ("offset" | "client", "height") => Ok(f32::from(bounds.size.height).round() as f64),
            // How far what it holds runs, from its own top left: its box, or past it where what it holds
            // runs on (a scroller's content, laid out whole and moved by its scroll).
            ("scroll", "width" | "height") => {
                let runs = targets::extent(page, element).unwrap_or(bounds);
                let size = match side {
                    "width" => {
                        let cut = targets::cut_short(page, element).unwrap_or(bounds.right());
                        runs.right().max(bounds.right()).max(cut) - bounds.left()
                    }
                    _ => runs.bottom().max(bounds.bottom()) - bounds.top(),
                };
                Ok(f32::from(size).round() as f64)
            }
            // How far the play scrolled it; a part it didn't scroll is at its start.
            ("scroll", "top" | "left") => {
                let scrolled = match element {
                    Element::Node(id) => self.scrolled.get(id).copied(),
                    _ => None,
                }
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
pub(super) fn side_of(bounds: Bounds<Pixels>, side: &str) -> Run<f64> {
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

/// Whether it is in a popover open from the story's start, as the play finds it before it does anything: Radix holds
/// back the animation of what it has yet to place (`animation: none`), so it isn't transparent then. A dialog, which
/// has no place to find, comes in at once.
fn coming_in(page: &Page, element: &Element) -> bool {
    let layer = match element {
        Element::Node(id) => page.node(*id).map(|node| node.layer),
        _ => targets::dom_of(page, element).map(|at| page.dom[at].layer),
    };
    layer.is_some_and(|layer| {
        layer > 0
            && !page
                .nodes
                .iter()
                .any(|node| node.layer == layer && node.modal)
    })
}

/// Whether an element shows, as jest-dom's `toBeVisible` reads it: there, and neither it nor anything it stands in
/// wholly transparent. Words are transparent where they were painted so; a part holding words, where all of them were.
fn visible(page: &Page, element: &Element) -> bool {
    if targets::transparent(page, element) {
        return false;
    }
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
            // What it stands in may be no element of the engine's (a dialog's box, as it comes): its words say so.
            let mut words = page.lines[element.lines.clone()].iter().peekable();
            let shows = words.peek().is_none() || words.any(|line| line.opacity > 0.);
            shows && element.visible && !element.bounds.is_empty()
        }),
    }
}

/// Where focus is, as a failure says it.
/// The role a tag has of itself, for those an element of words may be.
fn role_of_tag(tag: &str) -> &'static str {
    match tag {
        "code" => "code",
        "strong" => "strong",
        "em" => "emphasis",
        "mark" => "mark",
        "time" => "time",
        "p" => "paragraph",
        "del" => "deletion",
        "ins" => "insertion",
        "a" => "link",
        "button" => "button",
        "li" => "listitem",
        "ul" | "ol" => "list",
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "heading",
        _ => "",
    }
}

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

#[cfg(test)]
mod tests {
    use super::super::page::{Line, Page};
    use gpui_kit::{bounds, point, px, size};

    /// Words painted transparent don't show, though no element of the engine's round them says it fades: a dialog's
    /// box, as it comes, is none.
    #[test]
    fn what_is_painted_transparent_does_not_show() {
        let at = bounds(point(px(0.), px(0.)), size(px(40.), px(16.)));
        let shows = |opacities: &[f32]| {
            let mut page = Page::default();
            page.lines = opacities.iter().map(|to| Line::painted(at, *to)).collect();
            let mut words = super::super::targets::tests::element("p", at, None);
            words.lines = 0..opacities.len();
            page.dom = vec![words];
            super::visible(&page, &super::targets::element_at(&page, 0))
        };
        assert!(!shows(&[0., 0.]));
        assert!(shows(&[0., 0.4]));
        assert!(shows(&[]));
    }
}
