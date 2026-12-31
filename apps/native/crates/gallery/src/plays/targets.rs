//! Targets found as Testing Library finds them, in what a frame published ([`Page`]): a role against the
//! accessibility tree, with its name, description and states; text, a label, a placeholder, a title or a value against
//! the text painted and what each node says; the story's root, the body, what has focus, the nearest of a role; one
//! kept by an earlier step. Each is looked for in the story's root, the whole document, or inside another.

use std::collections::HashMap;

use gpui_kit::{Bounds, Pixels, Point, Size, point, px, size};

use super::{
    page::{Block, Line, Page},
    script::{By, Nearest, RoleStates, Scope, Target, Text, Walk},
};

/// An element as a play holds it: a node of the tree, a block of text, the story's root or the body. A node is the
/// same from frame to frame by its id; a block by its words, the part it is in and which of the same it is there.
#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Node(u64),
    Text(TextAt),
    Root,
    Body,
    /// An element the kit's CSS engine drew, as a selector finds it.
    Dom(DomAt),
}

/// An element of the CSS engine's, the same from frame to frame by what the engine keeps it by, where it does (a row
/// takes `.lifted` as it is dragged), and by its tag and classes and which of the same it is.
#[derive(Clone, Debug, PartialEq)]
pub struct DomAt {
    pub key: String,
    pub nth: usize,
    pub kept: Option<u64>,
}

fn dom_key(element: &althar_kit::observe::Dom) -> String {
    let classes: Vec<&str> = element.classes.iter().map(|class| class.as_ref()).collect();
    format!("{}.{}", element.tag, classes.join("."))
}

/// The CSS engine's element at `at` as an element found.
pub fn element_at(page: &Page, at: usize) -> Element {
    Element::Dom(dom_at(page, at))
}

/// Whether two found are one element: the node of one and the element the engine drew for it are.
pub fn same(page: &Page, one: &Element, two: &Element) -> bool {
    one == two
        || match (one, two) {
            (Element::Root | Element::Body, _) | (_, Element::Root | Element::Body) => false,
            _ => {
                let (one, two) = (dom_of(page, one), dom_of(page, two));
                one.is_some() && one == two
            }
        }
}

/// The element the CSS engine drew that an element found surely is: itself, or its node's; not one that merely has its
/// box, or its words.
pub fn drawn_as(page: &Page, element: &Element) -> Option<usize> {
    match element {
        Element::Node(id) => page.dom_of_node(*id),
        Element::Dom(at) => dom_index(page, at),
        Element::Text(_) => dom_of(page, element),
        Element::Root | Element::Body => None,
    }
}

/// How far the CSS engine's element `at` has scrolled, across and down, and how far it goes; `None` where it doesn't.
pub fn scroll_of(page: &Page, at: usize) -> Option<(Point<Pixels>, Point<Pixels>)> {
    let kept = page.dom[at].interactive.as_ref()?;
    let far = *kept.scroll.as_ref()?.borrow();
    let content = content_of(page, at)?;
    // To its end by whole pixels of the display, as GPUI and Chromium have it.
    let scale = page.scale.max(1.);
    let whole = |at: Pixels| (at * scale + px(0.5)).floor() / scale;
    let room = |content: Pixels, start: Pixels, own: Pixels| {
        (whole(start + content) - whole(start + own)).max(px(0.))
    };
    let (start, own) = (kept.bounds.origin, kept.bounds.size);
    Some((
        point(-far.x, -far.y),
        point(
            room(content.width, start.x, own.width),
            room(content.height, start.y, own.height),
        ),
    ))
}

/// How large what a scroller holds is, as `scrollWidth` and `scrollHeight` count it: less what stands over its top or
/// its left (a list pulled up by its margin), which no scroll reaches.
pub fn content_of(page: &Page, at: usize) -> Option<Size<Pixels>> {
    let kept = page.dom[at].interactive.as_ref()?;
    let start = kept.bounds.origin + *kept.scroll.as_ref()?.borrow();
    let held = page.dom.iter().filter(|dom| dom.parent == Some(at));
    let first = held.fold(start, |first, dom| first.min(&dom.bounds.origin));
    // What is laid out in it, and the room its padding keeps around that.
    let padding = |side: &str| {
        let kept = computed(&page.dom[at], side).and_then(|far| far.strip_suffix("px"));
        px(kept.and_then(|far| far.parse().ok()).unwrap_or_default())
    };
    Some(size(
        kept.content.width + padding("padding-left") + padding("padding-right")
            - (start.x - first.x),
        kept.content.height + padding("padding-top") + padding("padding-bottom")
            - (start.y - first.y),
    ))
}

/// The scroller an element is, with how far it has scrolled and how far it goes.
pub fn scrolls(page: &Page, element: &Element) -> Option<(usize, Point<Pixels>, Point<Pixels>)> {
    let at = drawn_as(page, element)?;
    scroll_of(page, at).map(|(far, most)| (at, far, most))
}

/// The scrollers holding an element, the innermost first.
pub fn scrollers(page: &Page, element: &Element) -> Vec<(usize, Point<Pixels>, Point<Pixels>)> {
    let mut found = Vec::new();
    let mut above = dom_of(page, element).and_then(|at| page.dom[at].parent);
    while let Some(at) = above {
        found.extend(scroll_of(page, at).map(|(far, most)| (at, far, most)));
        above = page.dom[at].parent;
    }
    found
}

/// The box of each line of words painted in an element, in order.
pub fn lines(page: &Page, element: &Element) -> Vec<Bounds<Pixels>> {
    let range = match (dom_of(page, element), element) {
        (Some(at), _) => page.dom[at].lines.clone(),
        (None, Element::Node(id)) => page
            .node(*id)
            .map(|node| node.lines.clone())
            .unwrap_or_default(),
        _ => 0..0,
    };
    let lines = page.lines.get(range).unwrap_or_default();
    lines.iter().map(|line| line.bounds).collect()
}

/// Whether focus is on an element: on its node, or on the element the engine drew for it.
pub fn focused(page: &Page, element: &Element) -> bool {
    match element {
        // A focused container's active descendant is what a screen reader says has focus.
        Element::Node(id) if page.focus == Some(*id) || page.active == Some(*id) => true,
        Element::Body => page.focus.is_none() && page.focus_dom.is_none(),
        Element::Root => false,
        _ => match dom_of(page, element) {
            Some(at) => {
                page.focus_dom == Some(at)
                    || page.dom[at].node.is_some() && page.dom[at].node == page.focus
            }
            None => false,
        },
    }
}

/// The elements `element` holds that `selector` matches, asked of it.
pub fn by_selector(
    page: &Page,
    element: &Element,
    selector: &super::selectors::Selector,
) -> Vec<Element> {
    let of = dom_of(page, element);
    (0..page.dom.len())
        .filter(|&at| match (element, of) {
            (Element::Body, _) => true,
            (Element::Root, _) => page.dom[at].layer == 0,
            (_, Some(of)) => at != of && page.dom_holds(of, at),
            (Element::Node(id), None) => page.node(*id).is_some_and(|node| {
                node.layer == page.dom[at].layer && inside(node.bounds, page.dom[at].bounds)
            }),
            (_, None) => false,
        })
        .filter(|&at| selector.matches_in(&page.dom, at, of))
        .map(|at| element_at(page, at))
        .collect()
}

/// What an element's computed style says of `name`, where it is kept.
fn computed<'a>(element: &'a althar_kit::observe::Dom, name: &str) -> Option<&'a str> {
    (element.computed.iter())
        .find(|(kept, _)| kept.as_ref() == name)
        .map(|(_, value)| value.as_ref())
}

/// `document.elementFromPoint`: the element drawn last over a point, of those that hold it. One whose pseudo-element
/// lies over all of a card holds what the card does.
pub fn from_point(page: &Page, at: Point<Pixels>) -> Option<Element> {
    let holds = |index: usize| {
        let element = &page.dom[index];
        let over = || {
            std::iter::successors(Some(index), |&at| page.dom[at].parent)
                .find(|&at| computed(&page.dom[at], "position").is_some_and(|it| it != "static"))
        };
        element.bounds.contains(&at)
            || element.over && over().is_some_and(|card| page.dom[card].bounds.contains(&at))
    };
    (0..page.dom.len())
        .filter(|&index| page.dom[index].visible && !page.is_span(index) && holds(index))
        .max_by_key(|&index| (page.dom[index].layer, index))
        .map(|index| element_at(page, index))
}

fn dom_at(page: &Page, at: usize) -> DomAt {
    let key = dom_key(&page.dom[at]);
    let nth = page.dom[..at]
        .iter()
        .filter(|element| dom_key(element) == key)
        .count();
    DomAt {
        key,
        nth,
        kept: page.dom[at].kept,
    }
}

/// The link or the button set in a line of words that a node is: known by its words, with which its name begins, in
/// an element drawn round it.
fn span_of(page: &Page, node: &super::page::Node) -> Option<usize> {
    let tag = match node.role? {
        "link" => "a",
        "button" => "button",
        _ => return None,
    };
    (0..page.dom.len()).find(|&at| {
        let dom = &page.dom[at];
        page.is_span(at)
            && dom.tag.as_ref() == tag
            && dom.layer == node.layer
            && dom.bounds.contains(&node.bounds.center())
            && !dom.text.trim().is_empty()
            && node.name.starts_with(dom.text.trim())
    })
}

/// The element of the CSS engine's an element found is, or is drawn as: itself where a selector or a walk found it;
/// for a node, the innermost of the engine's elements in the same box, which a node of its draws as the web's
/// element does.
pub fn dom_of(page: &Page, element: &Element) -> Option<usize> {
    match element {
        Element::Dom(at) => dom_index(page, at),
        Element::Node(id) => page.dom_of_node(*id).or_else(|| {
            let node = page.node(*id)?;
            page.dom
                .iter()
                .enumerate()
                .filter(|(at, dom)| {
                    !page.is_span(*at) && dom.layer == node.layer && dom.bounds == node.bounds
                })
                .map(|(at, _)| at)
                .next_back()
                .or_else(|| span_of(page, node))
        }),
        // Words found by what they say: the innermost of the engine's elements whose painted lines hold them, or
        // the span of its line whose words they are, as `getByText` finds the element whose own text matches.
        Element::Text(text) => {
            let words = block(page, text)?;
            let holder = page
                .dom
                .iter()
                .enumerate()
                .filter(|(at, dom)| {
                    !page.is_span(*at)
                        && dom.layer == words.layer
                        && dom.lines.start <= words.lines.start
                        && dom.lines.end >= words.lines.end
                })
                .map(|(at, _)| at)
                .next_back();
            let Some(holder) = holder else {
                return dom_of(page, &Element::Node(text.node?));
            };
            let span = (holder + 1..page.dom.len())
                .take_while(|at| page.is_span(*at))
                .filter(|at| super::script::collapse(&page.dom[*at].text) == text.text)
                .last();
            Some(span.unwrap_or(holder))
        }
        Element::Root | Element::Body => None,
    }
}

/// Whether an element, or anything it stands in, is wholly transparent (`opacity: 0`): as the CSS engine has it, and
/// where what fades is no element of its (a dialog coming in), as it was painted, itself or the words in it.
pub fn transparent(page: &Page, element: &Element) -> bool {
    let first = dom_of(page, element);
    let mut node = match element {
        Element::Node(id) => Some(*id),
        _ => None,
    };
    let mut at = first;
    while let Some(index) = at {
        let dom = &page.dom[index];
        if computed(dom, "opacity") == Some("0") {
            return true;
        }
        node = node.or(dom.node);
        at = dom.parent;
    }
    match (node.and_then(|id| page.node(id)), first) {
        (Some(node), _) => node.transparent,
        (None, Some(index)) => {
            let lines = page.lines.get(page.dom[index].lines.clone());
            let lines = lines.unwrap_or_default();
            !lines.is_empty() && lines.iter().all(|line| line.opacity == 0.)
        }
        (None, None) => false,
    }
}

/// Where an element of the CSS engine's is in the page now.
pub fn dom_index(page: &Page, at: &DomAt) -> Option<usize> {
    // Two may be kept by one name: which of them it is, its tag says, as its classes may change; and else its classes.
    let tag = at.key.split('.').next();
    let only = |all: &mut dyn Iterator<Item = usize>| {
        let only = all.next()?;
        all.next().is_none().then_some(only)
    };
    let kept = at.kept.and_then(|kept| {
        let all: Vec<usize> = (0..page.dom.len())
            .filter(|&one| page.dom[one].kept == Some(kept))
            .collect();
        let tagged = |&one: &usize| Some(page.dom[one].tag.as_ref()) == tag;
        only(&mut all.iter().copied())
            .or_else(|| only(&mut all.iter().copied().filter(|one| tagged(one))))
    });
    kept.or_else(|| {
        page.dom
            .iter()
            .enumerate()
            .filter(|(_, element)| dom_key(element) == at.key)
            .nth(at.nth)
            .map(|(index, _)| index)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextAt {
    pub text: String,
    pub node: Option<u64>,
    pub layer: usize,
    pub nth: usize,
}

/// What a query found, or a find kept: one element (or none, where it may find none), or a list.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    One(Option<Element>),
    Many(Vec<Element>),
}

/// The elements earlier steps kept, by name.
#[derive(Default)]
pub struct Refs(HashMap<String, Found>);

impl Refs {
    pub fn keep(&mut self, name: &str, found: Found) {
        self.0.insert(name.to_owned(), found);
    }

    pub fn get(&self, name: &str) -> Option<&Found> {
        self.0.get(name)
    }
}

/// Why a target found nothing, or not one thing.
pub type Why = String;

/// What `target` finds in `page` now: `getBy…`'s one (failing on none or several), `queryBy…`'s one or none where
/// `optional`, or every match where it asks for all.
pub fn find(page: &Page, refs: &Refs, target: &Target, optional: bool) -> Result<Found, Why> {
    let at = |list: &[Element], index: i64| -> Option<Element> {
        let len = list.len() as i64;
        let index = if index < 0 { len + index } else { index };
        (0..len)
            .contains(&index)
            .then(|| list[index as usize].clone())
    };
    match &target.by {
        By::Ref(name) => {
            let kept = refs
                .get(name)
                .ok_or_else(|| format!("nothing was kept as {name}"))?;
            match (target.index, kept) {
                (None, kept) => Ok(kept.clone()),
                (Some(index), Found::Many(list)) => match at(list, index) {
                    Some(element) => Ok(Found::One(Some(element))),
                    None if optional => Ok(Found::One(None)),
                    None => Err(format!("{name} has no item {index}")),
                },
                (Some(_), Found::One(_)) => Err(format!("{name} isn't a list")),
            }
        }
        By::Focused => Ok(Found::One(Some(match (page.focus, page.focus_dom) {
            (Some(node), _) => Element::Node(node),
            (None, Some(at)) => element_at(page, at),
            (None, None) => Element::Body,
        }))),
        By::Given(found) => match (found, target.all) {
            (Found::One(None), false) if optional => Ok(Found::One(None)),
            (Found::One(None), false) => Err("it isn't there".into()),
            (Found::Many(_), false) => Err("a list, not one element".into()),
            (Found::One(_), true) => Err("not a list".into()),
            (found, _) => Ok(found.clone()),
        },
        By::Js(_) => Err("an expression not worked out".into()),
        By::Root => Ok(Found::One(Some(Element::Root))),
        By::Body => Ok(Found::One(Some(Element::Body))),
        By::Walk { walk, of } => {
            let Some(from) = from(page, refs, of, optional)? else {
                return Ok(Found::One(None));
            };
            let Some(at) = dom_of(page, &from) else {
                // Before a dialog is the shade it stands on, which is over all the window.
                let dialog = matches!(&from, Element::Node(id) if page
                    .node(*id)
                    .is_some_and(|node| node.role == Some("dialog")));
                if dialog && matches!(walk, Walk::Previous) {
                    return Ok(Found::One(Some(Element::Body)));
                }
                return Err(
                    "native can't walk the document from it: the CSS engine didn't draw it".into(),
                );
            };
            let parent = page.dom[at].parent;
            let siblings = || {
                page.dom
                    .iter()
                    .enumerate()
                    .filter(move |(_, element)| element.parent == parent && parent.is_some())
                    .map(|(index, _)| index)
            };
            let found: Vec<usize> = match walk {
                Walk::Parent => parent.into_iter().collect(),
                Walk::Previous => siblings()
                    .take_while(|index| *index != at)
                    .last()
                    .into_iter()
                    .collect(),
                Walk::Next => siblings()
                    .skip_while(|index| *index != at)
                    .nth(1)
                    .into_iter()
                    .collect(),
                Walk::Children => page
                    .dom
                    .iter()
                    .enumerate()
                    .filter(|(_, element)| element.parent == Some(at))
                    .map(|(index, _)| index)
                    .collect(),
            };
            let found: Vec<Element> = found
                .into_iter()
                .map(|index| Element::Dom(dom_at(page, index)))
                .collect();
            if target.all {
                return Ok(Found::Many(found));
            }
            match found.into_iter().next() {
                Some(element) => Ok(Found::One(Some(element))),
                None if optional || *walk != Walk::Parent => Ok(Found::One(None)),
                None => Err("its parent isn't one the CSS engine drew".into()),
            }
        }
        By::Closest { nearest, of } => {
            let Some(from) = from(page, refs, of, optional)? else {
                return Ok(Found::One(None));
            };
            // A role, up the accessibility tree, where a part there has it.
            if let Nearest::Role(role) = nearest {
                let mut at = match &from {
                    Element::Node(id) => Some(*id),
                    Element::Text(text) => text.node,
                    // An element of the CSS engine's (what `getByText` finds by its own words): the node that
                    // draws it, or the nearest element holding it that a node draws, and up from there.
                    Element::Dom(found) => {
                        let mut index = dom_index(page, found);
                        let mut node = None;
                        while let Some(here) = index {
                            let element = &page.dom[here];
                            node = (page.nodes.iter().rev())
                                .find(|node| {
                                    !page.is_span(here)
                                        && node.layer == element.layer
                                        && node.bounds == element.bounds
                                })
                                .map(|node| node.id);
                            if node.is_some() {
                                break;
                            }
                            index = element.parent;
                        }
                        node
                    }
                    Element::Root | Element::Body => None,
                };
                while let Some(node) = at.and_then(|id| page.node(id)) {
                    if node.role == Some(role.as_str()) {
                        return Ok(Found::One(Some(Element::Node(node.id))));
                    }
                    at = node.parent;
                }
            }
            // Else up the elements the CSS engine drew, from the one it is or is drawn in, by their tags and
            // attributes, as `closest()` reads the document.
            let selector = super::selectors::Selector::read(&nearest.selector())?;
            let said = match nearest {
                Nearest::Role(role) => format!("is a {role}"),
                Nearest::Selector(selector) => format!("matches {selector}"),
            };
            let mut at = dom_of(page, &from);
            if at.is_none() && matches!(nearest, Nearest::Selector(_)) {
                return Err(
                    "native can't walk the document from it: the CSS engine didn't draw it".into(),
                );
            }
            while let Some(index) = at {
                if selector.matches(&page.dom, index) {
                    return Ok(Found::One(Some(Element::Dom(dom_at(page, index)))));
                }
                at = page.dom[index].parent;
            }
            match optional {
                true => Ok(Found::One(None)),
                false => Err(format!("nothing holding it {said}")),
            }
        }
        _ => {
            let all = query(page, refs, target)?;
            if target.all {
                return match target.index {
                    None => Ok(Found::Many(all)),
                    Some(index) => match at(&all, index) {
                        Some(element) => Ok(Found::One(Some(element))),
                        None if optional => Ok(Found::One(None)),
                        None => Err(format!("no item {index} of {} found", all.len())),
                    },
                };
            }
            match all.len() {
                1 => Ok(Found::One(all.into_iter().next())),
                0 if optional => Ok(Found::One(None)),
                0 => Err("found nothing".into()),
                // `querySelector` finds the first of however many match; `getBy…` exactly one.
                _ if matches!(target.by, By::Selector(_)) => Ok(Found::One(all.into_iter().next())),
                many => Err(format!("found {many}, not one")),
            }
        }
    }
}

/// The one element `target` finds.
pub fn one(page: &Page, refs: &Refs, target: &Target) -> Result<Element, Why> {
    match find(page, refs, target, false)? {
        Found::One(Some(element)) => Ok(element),
        Found::One(None) => Err("it isn't there".into()),
        Found::Many(_) => Err("a list, not one element".into()),
    }
}

/// The element a walk starts from. Where the walk may find nothing (`kept[0]?.closest(…)`), one kept before that
/// isn't there (a list with no such item, a `queryBy…` that found none) starts none; anything else is found as ever.
fn from(page: &Page, refs: &Refs, of: &Target, optional: bool) -> Result<Option<Element>, Why> {
    if optional
        && matches!(of.by, By::Ref(_))
        && let Found::One(None) = find(page, refs, of, true)?
    {
        return Ok(None);
    }
    one(page, refs, of).map(Some)
}

/// Every element a query matches, in the document's order.
fn query(page: &Page, refs: &Refs, target: &Target) -> Result<Vec<Element>, Why> {
    let within = match &target.scope {
        Scope::Root => Within::Layer(0),
        Scope::Document => Within::All,
        Scope::Within(outer) => match one(page, refs, outer)? {
            Element::Node(id) => Within::Node(id),
            Element::Root => Within::Layer(0),
            Element::Body => Within::All,
            Element::Text(_) => Within::Nothing,
            // Within an element that is a node, what the tree has under it.
            Element::Dom(at) => match dom_index(page, &at) {
                Some(index) => match page.dom[index].node.filter(|id| page.node(*id).is_some()) {
                    Some(id) => Within::Node(id),
                    None => Within::Dom(index),
                },
                None => Within::Nothing,
            },
        },
    };
    let nodes = page.nodes.iter().filter(|node| match within {
        Within::All => true,
        Within::Layer(layer) => node.layer == layer,
        Within::Node(outer) => node.id != outer && page.holds(outer, node.id),
        Within::Dom(outer) => {
            page.dom[outer].layer == node.layer && inside(page.dom[outer].bounds, node.bounds)
        }
        Within::Nothing => false,
    });
    // Whether the CSS engine's element `at` is where the query looks.
    let dom_here = |at: usize| {
        let element = &page.dom[at];
        match within {
            Within::All => true,
            Within::Layer(layer) => element.layer == layer,
            Within::Node(outer) => match page.dom_of_node(outer) {
                Some(outer) => outer != at && page.dom_holds(outer, at),
                None => page.node(outer).is_some_and(|node| {
                    node.layer == element.layer && inside(node.bounds, element.bounds)
                }),
            },
            Within::Dom(outer) => outer != at && page.dom_holds(outer, at),
            Within::Nothing => false,
        }
    };
    if let By::Selector(selector) = &target.by {
        let selector = super::selectors::Selector::read(selector)?;
        return Ok((0..page.dom.len())
            .filter(|&at| dom_here(at) && selector.matches(&page.dom, at))
            .map(|at| Element::Dom(dom_at(page, at)))
            .collect());
    }
    // `getByTitle`: a node's tooltip, or the `title` an element of the CSS engine's was drawn with (which shows the
    // browser's tooltip on the web, and has no node of its own).
    if let By::Title(text) = &target.by {
        let nodes: Vec<&super::page::Node> = nodes
            .clone()
            .filter(|node| node.tooltip.as_ref().is_some_and(|said| text.matches(said)))
            .collect();
        let titled = (0..page.dom.len()).filter(|&at| {
            dom_here(at)
                && page.dom[at]
                    .attrs
                    .iter()
                    .any(|(name, value)| name.as_ref() == "title" && text.matches(value))
                && !nodes.iter().any(|node| node.bounds == page.dom[at].bounds)
        });
        let mut found: Vec<Element> = nodes.iter().map(|node| Element::Node(node.id)).collect();
        found.extend(titled.map(|at| Element::Dom(dom_at(page, at))));
        return Ok(found);
    }
    let matching = |text: &Text, of: &dyn Fn(&super::page::Node) -> Option<String>| {
        nodes
            .clone()
            .filter(|node| of(node).is_some_and(|said| text.matches(&said)))
            .map(|node| Element::Node(node.id))
            .collect::<Vec<_>>()
    };
    Ok(match &target.by {
        By::Role {
            role,
            name,
            description,
            states,
        } => nodes
            .clone()
            .filter(|node| {
                node.role == Some(role.as_str())
                    && name
                        .as_ref()
                        .is_none_or(|name| name.names(&node.name) || titled(page, node, name))
                    && description
                        .as_ref()
                        .is_none_or(|description| description.matches(&node.description))
                    && has(node, states)
            })
            .map(|node| Element::Node(node.id))
            .collect(),
        By::Text(text) => {
            let mut found = texts(page, &within, text);
            if let Some(ignore) = &target.ignore {
                let ignore = super::selectors::Selector::read(ignore)?;
                found.retain(|element| {
                    dom_of(page, element).is_none_or(|at| !ignore.matches(&page.dom, at))
                });
            }
            let Some(matching) = &target.matching else {
                return Ok(found);
            };
            // Only those whose element matches the selector: the innermost of the CSS engine's that holds the words.
            let selector = super::selectors::Selector::read(matching)?;
            let mut kept = Vec::new();
            for element in found {
                let Some(at) = dom_of(page, &element) else {
                    return Err(format!(
                        "native can't tell whether what holds the words matches {matching}: the CSS engine didn't draw it"
                    ));
                };
                if selector.matches(&page.dom, at) {
                    kept.push(element);
                }
            }
            kept
        }
        // A field's label is its name; `aria-label` on anything is too, as `getByLabelText` finds both.
        By::Label(text) => {
            let mut found = matching(text, &|node| {
                (!node.name.is_empty() && !named_by_content(node.role)).then(|| node.name.clone())
            });
            // A `<label>`'s own words name the field it holds, as `getByLabelText` reads them: what a button or a
            // field inside it says is no part of them, though it is of the field's name.
            if found.is_empty() {
                let labels = (0..page.dom.len()).filter(|&at| {
                    let element = &page.dom[at];
                    dom_here(at)
                        && element.tag.as_ref() == "label"
                        && text.matches(&super::script::collapse(&element.text))
                });
                for label in labels {
                    let label = &page.dom[label];
                    let held = page.nodes.iter().find(|node| {
                        node.layer == label.layer
                            && inside(label.bounds, node.bounds)
                            && !node.name.is_empty()
                            && !named_by_content(node.role)
                    });
                    found.extend(held.map(|node| Element::Node(node.id)));
                }
            }
            // An `aria-label` inside a button, whose parts are no nodes of the tree, is the element's all the same.
            if found.is_empty() {
                let named = (0..page.dom.len()).filter(|&at| {
                    dom_here(at)
                        && (page.dom[at].attrs.iter())
                            .any(|(name, said)| name.as_ref() == "aria-label" && text.matches(said))
                });
                found.extend(named.map(|at| element_at(page, at)));
            }
            found
        }
        By::Placeholder(text) => matching(text, &|node| node.placeholder.clone()),
        By::DisplayValue(text) => matching(text, &|node| node.value.clone()),
        By::AltText(text) => matching(text, &|node| {
            (node.role == Some("img")).then(|| node.name.clone())
        }),
        By::TestId(id) => (0..page.dom.len())
            .filter(|&at| {
                dom_here(at)
                    && (page.dom[at].attrs.iter())
                        .any(|(name, value)| name.as_ref() == "data-testid" && value.as_ref() == id)
            })
            .map(|at| Element::Dom(dom_at(page, at)))
            .collect(),
        By::Ref(_)
        | By::Focused
        | By::Root
        | By::Body
        | By::Closest { .. }
        | By::Walk { .. }
        | By::Selector(_)
        | By::Js(_)
        | By::Given(_)
        | By::Title(_) => {
            unreachable!("found without a query")
        }
    })
}

enum Within {
    All,
    Layer(usize),
    Node(u64),
    Dom(usize),
    Nothing,
}

/// Whether a heading's `title` is the name asked for: Testing Library takes it over what the heading holds, where
/// Chromium's tree has the words of the button in it.
fn titled(page: &Page, node: &super::page::Node, name: &Text) -> bool {
    node.role == Some("heading")
        && (page.dom.iter())
            .filter(|element| element.bounds == node.bounds)
            .flat_map(|element| element.attrs.iter())
            .any(|(attr, value)| attr.as_ref() == "title" && name.names(value))
}

/// Roles whose name comes from what they hold, which no label gives them.
fn named_by_content(role: Option<&str>) -> bool {
    matches!(
        role,
        Some(
            "button"
                | "link"
                | "heading"
                | "tab"
                | "option"
                | "menuitem"
                | "menuitemcheckbox"
                | "menuitemradio"
                | "listitem"
                | "gridcell"
                | "cell"
                | "row"
                | "tooltip"
                | "treeitem"
        )
    )
}

/// Whether a node is in the states a role query asks for, as `getByRole`'s filters read them.
fn has(node: &super::page::Node, states: &RoleStates) -> bool {
    let toggled = |on: bool| node.toggled == Some(if on { "true" } else { "false" });
    states.level.is_none_or(|level| node.level == Some(level))
        && states
            .checked
            .is_none_or(|checked| !node.pressable && toggled(checked))
        && states
            .pressed
            .is_none_or(|pressed| node.pressable && toggled(pressed))
        && states
            .selected
            .is_none_or(|selected| node.selected.unwrap_or(false) == selected)
        && states
            .expanded
            .is_none_or(|expanded| node.expanded == Some(expanded))
        && states.busy.is_none_or(|busy| node.busy == busy)
        && states.current.as_ref().is_none_or(|current| match current {
            serde_json::Value::Bool(true) => node.current.as_deref().is_some_and(|c| c != "false"),
            serde_json::Value::Bool(false) => node.current.as_deref().is_none_or(|c| c == "false"),
            serde_json::Value::String(want) => node.current.as_deref() == Some(want.as_str()),
            _ => false,
        })
}

/// The blocks of text a text query matches, as `getByText` matches an element's own words: a block whose words match,
/// and where none of a wrapped block does, a line of it alone (two elements one above the other may read as one
/// block). A block cut with "…" holds more than shows: it matches words it starts.
fn texts(page: &Page, within: &Within, text: &Text) -> Vec<Element> {
    let inside = |block: &Block| match *within {
        Within::All => true,
        Within::Layer(layer) => block.layer == layer,
        Within::Node(outer) => page.node(outer).is_some_and(|node| {
            block.layer == node.layer
                && block.lines.start >= node.lines.start
                && block.lines.end <= node.lines.end
        }),
        Within::Dom(outer) => {
            let element = &page.dom[outer];
            block.layer == element.layer
                && block.lines.start >= element.lines.start
                && block.lines.end <= element.lines.end
        }
        Within::Nothing => false,
    };
    let mut found = Vec::new();
    // An element of the CSS engine's is found by its own words, as Testing Library finds an element: neither by the
    // words of what it holds, nor by its `::before` and `::after`.
    let held = |element: &althar_kit::observe::Dom| match *within {
        Within::All => true,
        Within::Layer(layer) => element.layer == layer,
        Within::Node(outer) => page.node(outer).is_some_and(|node| {
            element.layer == node.layer
                && element.lines.start >= node.lines.start
                && element.lines.end <= node.lines.end
                && !element.lines.is_empty()
        }),
        // Found among an element's own, by what holds it: below.
        Within::Dom(_) | Within::Nothing => false,
    };
    let mut owned = vec![false; page.dom.len()];
    // What a node holds may be drawn after it, above the page, as a card on its way to its lane is.
    let around = match *within {
        Within::Node(outer) => page.dom.iter().position(|dom| dom.node == Some(outer)),
        _ => None,
    };
    for (at, element) in page.dom.iter().enumerate() {
        let own = super::script::collapse(&element.text);
        if own.is_empty() {
            continue;
        }
        owned[at] = true;
        let inside = match *within {
            Within::Dom(outer) => outer != at && page.dom_holds(outer, at),
            _ => held(element) || around.is_some_and(|outer| page.dom_holds(outer, at)),
        };
        if inside && text.matches(&own) {
            found.push(Element::Dom(dom_at(page, at)));
        }
    }
    // A block of words set by an element of the engine's with words of its own is that element's: found by it.
    let engines = |block: &Block| {
        page.dom
            .iter()
            .enumerate()
            .filter(|(at, element)| {
                !page.is_span(*at)
                    && element.layer == block.layer
                    && element.lines.start <= block.lines.start
                    && block.lines.end <= element.lines.end
            })
            // The innermost: of those holding the same lines, the last, which is inside the others.
            .min_by_key(|(at, element)| (element.lines.len(), std::cmp::Reverse(*at)))
            .is_some_and(|(at, element)| {
                let own = super::script::collapse(&element.text);
                let own = own.trim();
                // Cut with "…", the block shows the start of the element's words.
                let cut = block.cut
                    && block
                        .text
                        .strip_suffix('…')
                        .is_some_and(|kept| own.starts_with(kept.trim_end()));
                // With no words of its own, the words are its spans': found by the span that says them.
                let spans = || {
                    (0..page.dom.len()).any(|span| {
                        page.is_span(span)
                            && owned[span]
                            && page.dom_holds(at, span)
                            && block
                                .text
                                .contains(super::script::collapse(&page.dom[span].text).trim())
                    })
                };
                // Painted in capitals by a `text-transform`, they are the element's words all the same.
                let capitals = block.text.contains(&own.to_uppercase());
                // Or the block is one of the lines its own words are set in.
                let line = super::script::collapse(&block.text);
                let line = line.trim();
                let within = !line.is_empty() && line != "…" && own.contains(line);
                // Or they are painted otherwise than written: in another case, broken over lines wherever they
                // wrap, cut with "…" where a clamp cuts them.
                let letters = |words: &str| -> String {
                    words
                        .chars()
                        .filter(|letter| !letter.is_whitespace())
                        .flat_map(char::to_lowercase)
                        .collect()
                };
                let (written, painted) = (letters(own), letters(&block.text));
                let painted = painted.trim_end_matches('…');
                let same = !painted.is_empty()
                    && (painted.contains(&written) || written.contains(painted));
                match owned[at] {
                    true => block.text.contains(own) || cut || capitals || within || same,
                    false => spans(),
                }
            })
    };
    // Words found already by the element that says them aren't found again as the block they are painted in.
    let said: Vec<usize> = (found.iter())
        .filter_map(|element| match element {
            Element::Dom(at) => dom_index(page, at),
            _ => None,
        })
        .collect();
    let again = |block: &Block| {
        said.iter().any(|&at| {
            let element = &page.dom[at];
            let middle = element.bounds.center();
            element.layer == block.layer
                && !element.bounds.is_empty()
                && match page.is_span(at) {
                    true => block.bounds.contains(&middle),
                    false => {
                        element.lines.start < block.lines.end
                            && block.lines.start < element.lines.end
                    }
                }
        })
    };
    for block in page
        .blocks
        .iter()
        .filter(|block| inside(block) && !engines(block) && !again(block))
    {
        if says(block, &block.text, text) {
            found.push(at(page, block, &block.text));
        } else if block.lines.len() > 1 {
            for line in &page.lines[block.lines.clone()] {
                let one = super::script::collapse(&line.text);
                if says(block, &one, text) {
                    found.push(Element::Text(TextAt {
                        nth: nth(page, &one, block.node, block.layer, line.bounds),
                        text: one,
                        node: block.node,
                        layer: block.layer,
                    }));
                }
            }
        }
    }
    found
}

/// Whether painted words say `text`: as they are, cut short where they end in "…", or in capitals where a
/// `text-transform` painted them so.
fn says(block: &Block, words: &str, text: &Text) -> bool {
    if text.matches(words) {
        return true;
    }
    // Words it starts: a block that is "…" alone (a line cut to nothing) starts every word, and says none.
    if let (Text::Exact(want), Some(kept)) = (text, words.strip_suffix('…'))
        && block.cut
        && !kept.trim_end().is_empty()
        && want.starts_with(kept.trim_end())
        && want.len() > kept.trim_end().len()
    {
        return true;
    }
    let capitals = words.chars().any(char::is_alphabetic) && !words.chars().any(char::is_lowercase);
    capitals && matches!(text, Text::Exact(want) if want.to_uppercase() == words)
}

/// A block as an element: its words, its part, and which of the same words in that part it is.
fn at(page: &Page, block: &Block, words: &str) -> Element {
    Element::Text(TextAt {
        text: words.to_owned(),
        node: block.node,
        layer: block.layer,
        nth: nth(page, words, block.node, block.layer, block.bounds),
    })
}

fn nth(page: &Page, words: &str, node: Option<u64>, layer: usize, bounds: Bounds<Pixels>) -> usize {
    page.blocks
        .iter()
        .filter(|block| block.node == node && block.layer == layer && block.text == words)
        .take_while(|block| block.bounds != bounds)
        .count()
}

/// Where a block of text kept is now, found again by its words, its part and its place among the same.
pub fn block<'a>(page: &'a Page, at: &TextAt) -> Option<&'a Block> {
    page.blocks
        .iter()
        .filter(|block| block.node == at.node && block.layer == at.layer && block.text == at.text)
        .nth(at.nth)
        .or_else(|| {
            // A line of a wrapped block, kept alone.
            page.blocks.iter().find(|block| {
                block.node == at.node
                    && block.layer == at.layer
                    && block.lines.len() > 1
                    && page.lines[block.lines.clone()]
                        .iter()
                        .any(|line| super::script::collapse(&line.text) == at.text)
            })
        })
}

/// An element's box now, as `getBoundingClientRect` gives it; none where it isn't there.
pub fn bounds(page: &Page, element: &Element) -> Option<Bounds<Pixels>> {
    match element {
        Element::Node(id) => page.node(*id).map(|node| node.bounds),
        Element::Text(at) => {
            let found = block(page, at)?;
            match found.text == at.text {
                true => Some(found.bounds),
                false => page.lines[found.lines.clone()]
                    .iter()
                    .find(|line| super::script::collapse(&line.text) == at.text)
                    .map(|line| line.bounds),
            }
        }
        Element::Root => Some(page.root),
        Element::Body => Some(page.viewport),
        Element::Dom(at) => dom_index(page, at).map(|index| page.dom[index].bounds),
    }
}

/// Whether an element is still there (`isConnected`).
pub fn connected(page: &Page, element: &Element) -> bool {
    bounds(page, element).is_some()
}

/// An element's text content: its words, each of its blocks in the order they were painted.
pub fn text_of(page: &Page, element: &Element) -> String {
    match element {
        Element::Node(id) => page.text_of(*id),
        Element::Text(at) if connected(page, element) => at.text.clone(),
        Element::Text(_) => String::new(),
        Element::Root => page
            .blocks
            .iter()
            .filter(|block| block.layer == 0)
            .map(|block| block.text.as_str())
            .collect(),
        Element::Body => page
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect(),
        Element::Dom(at) => {
            dom_index(page, at).map_or_else(String::new, |index| page.dom_text(index))
        }
    }
}

/// Whether the box `inner` lies within `outer`.
fn inside(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.top() >= outer.top()
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

/// How far the words an element cuts short with "…" would run on whole. The frame painted only what shows, so it is by
/// their letters: as wide each as those that show. `None` where it cuts none of its own on a line of their own: words
/// clamped to a few lines wrap, and run no wider.
pub fn cut_short(page: &Page, element: &Element) -> Option<Pixels> {
    let own = &page.dom[dom_of(page, element)?];
    let whole = super::script::collapse(&own.text).chars().count();
    let block = (page.blocks.iter()).find(|block| {
        block.cut
            && block.lines.len() == 1
            && block.lines.start >= own.lines.start
            && block.lines.end <= own.lines.end
    })?;
    let shown = block.text.chars().count();
    (whole > shown).then(|| {
        block.bounds.left() + block.bounds.size.width * (whole as f32 / shown.max(1) as f32)
    })
}

/// The box round everything an element holds, drawn or laid out out of sight: the nodes and the CSS engine's
/// elements in it, and the lines painted in it. `None` where it holds nothing.
pub fn extent(page: &Page, element: &Element) -> Option<Bounds<Pixels>> {
    let mut boxes: Vec<Bounds<Pixels>> = Vec::new();
    match element {
        Element::Node(id) => {
            let node = page.node(*id)?;
            boxes.extend(
                page.nodes
                    .iter()
                    .filter(|inner| inner.id != *id && page.holds(*id, inner.id))
                    .map(|inner| inner.bounds),
            );
            let lines = page.lines.get(node.lines.clone()).unwrap_or_default();
            boxes.extend(lines.iter().map(|line| line.bounds));
        }
        Element::Dom(at) => {
            let index = dom_index(page, at)?;
            let outer = &page.dom[index];
            boxes.extend(
                (0..page.dom.len())
                    .filter(|&inner| inner != index && page.dom_holds(index, inner))
                    .map(|inner| page.dom[inner].bounds),
            );
            // Words kept for a screen reader alone, in a box that shows nothing of them, run nowhere.
            let shown =
                |line: &&Line| line.mask.size.width > px(1.) && line.mask.size.height > px(1.);
            let lines = page.lines.get(outer.lines.clone()).unwrap_or_default();
            boxes.extend(lines.iter().filter(shown).map(|line| line.bounds));
        }
        _ => return None,
    }
    boxes.into_iter().reduce(|one, two| one.union(&two))
}

/// Whether `outer` holds `inner`, or is it (`contains`).
pub fn holds(page: &Page, outer: &Element, inner: &Element) -> bool {
    match (outer, inner) {
        (Element::Body, _) => true,
        (Element::Root, Element::Body) => false,
        (Element::Root, other) => layer_of(page, other) == Some(0),
        (Element::Node(outer), Element::Node(inner)) => page.holds(*outer, *inner),
        (Element::Node(outer), Element::Text(at)) => {
            at.node.is_some_and(|inner| page.holds(*outer, inner))
        }
        (Element::Text(a), Element::Text(b)) => a == b,
        (Element::Dom(outer), Element::Dom(inner)) => {
            match (dom_index(page, outer), dom_index(page, inner)) {
                (Some(outer), Some(inner)) => page.dom_holds(outer, inner),
                _ => false,
            }
        }
        (Element::Dom(_), _) | (Element::Node(_), Element::Dom(_)) => {
            match (
                bounds(page, outer),
                bounds(page, inner),
                layer_of(page, outer),
                layer_of(page, inner),
            ) {
                (Some(around), Some(within), Some(one), Some(two)) => {
                    one == two && inside(around, within)
                }
                _ => false,
            }
        }
        _ => false,
    }
}

fn layer_of(page: &Page, element: &Element) -> Option<usize> {
    match element {
        Element::Node(id) => page.node(*id).map(|node| node.layer),
        Element::Text(at) => Some(at.layer),
        Element::Root => Some(0),
        Element::Body => None,
        Element::Dom(at) => dom_index(page, at).map(|index| page.dom[index].layer),
    }
}

/// Where an element is in the document's order: its layer, then where its first words were painted (a node before
/// the words it holds).
pub fn order(page: &Page, element: &Element) -> Option<(usize, usize, usize)> {
    match element {
        Element::Node(id) => {
            let node = page.node(*id)?;
            Some((node.layer, node.lines.start, 0))
        }
        Element::Text(at) => block(page, at).map(|block| (block.layer, block.lines.start, 1)),
        Element::Root | Element::Body => Some((0, 0, 0)),
        Element::Dom(at) => dom_index(page, at).map(|index| {
            let element = &page.dom[index];
            (element.layer, element.lines.start, 0)
        }),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use althar_kit::observe::Dom;
    use gpui_kit::{Bounds, SharedString, point, px, size};

    use super::{DomAt, Element, extent, says};
    use crate::plays::{
        page::{Block, Page},
        script::Text,
    };

    fn cut(text: &str) -> Block {
        Block {
            text: text.to_owned(),
            lines: 0..1,
            bounds: Bounds::default(),
            opacity: 1.,
            node: None,
            layer: 0,
            cut: true,
        }
    }

    /// A block cut with "…" says the words it starts; one cut to nothing but its "…" (hidden words in a line that
    /// cuts what doesn't fit) says none, where it would start any.
    #[test]
    fn a_block_cut_to_nothing_says_no_words() {
        let want = Text::Exact("Checks running".into());
        assert!(says(&cut("Checks ru…"), "Checks ru…", &want));
        assert!(!says(&cut("…"), "…", &want));
        assert!(!says(&cut(" …"), " …", &want));
    }

    pub(in crate::plays) fn element(
        tag: &str,
        bounds: Bounds<gpui_kit::Pixels>,
        parent: Option<usize>,
    ) -> Dom {
        Dom {
            tag: SharedString::from(tag.to_owned()),
            classes: Vec::new(),
            attrs: Vec::new(),
            bounds,
            parent,
            layer: 0,
            lines: 0..0,
            visible: true,
            text: SharedString::default(),
            says: Vec::new(),
            place: (0, 0),
            within: None,
            kept: None,
            node: None,
            interactive: None,
            spans: Vec::new(),
            style: Vec::new(),
            computed: Vec::new(),
            over: false,
            carried: None,
        }
    }

    /// A card's title is pressed anywhere on the card, as its `::after` lies over it, but where the card's own button is.
    #[test]
    fn a_title_that_lies_over_its_card_is_what_is_pressed_there() {
        let box_at = |x: f32, y: f32, across: f32, down: f32| {
            Bounds::new(point(px(x), px(y)), size(px(across), px(down)))
        };
        let mut page = Page::default();
        let mut card = element("article", box_at(0., 0., 100., 100.), None);
        card.computed = vec![("position".into(), "relative".into())];
        let mut title = element("button", box_at(10., 60., 80., 10.), Some(0));
        title.over = true;
        page.dom = vec![
            card,
            element("img", box_at(10., 10., 80., 40.), Some(0)),
            title,
            element("input", box_at(10., 80., 20., 10.), Some(0)),
        ];
        let pressed = |x: f32, y: f32| super::from_point(&page, point(px(x), px(y)));
        assert_eq!(pressed(50., 30.), Some(super::element_at(&page, 2)));
        assert_eq!(pressed(15., 85.), Some(super::element_at(&page, 3)));
        assert_eq!(pressed(150., 30.), None);
    }

    /// What is in an element at `opacity: 0` doesn't show, however it is drawn itself; in one part faded, it does.
    #[test]
    fn what_a_transparent_element_holds_is_transparent() {
        let mut page = Page::default();
        let at = |opacity: &str, parent| {
            let mut element = element("div", Bounds::default(), parent);
            element.computed = vec![("opacity".into(), opacity.to_owned().into())];
            element
        };
        page.dom = vec![
            at("0", None),
            at("1", Some(0)),
            at("0.5", None),
            at("1", Some(2)),
        ];
        let transparent = |index| super::transparent(&page, &super::element_at(&page, index));
        assert_eq!([0, 1, 2, 3].map(transparent), [true, true, false, false]);
    }

    /// A scroller goes as far as its padding and what it holds are longer than it, as `scrollHeight` counts them.
    #[test]
    fn a_scroller_goes_to_the_end_of_its_padding() {
        let mut page = Page::default();
        let place = Bounds::new(point(px(0.), px(40.)), size(px(100.), px(200.)));
        let mut scroller = element("div", place, None);
        scroller.computed = vec![("padding-top".into(), "30px".into())];
        scroller.interactive = Some(gpui_kit::KeptInteractive {
            bounds: place,
            focus: None,
            scroll: Some(Default::default()),
            content: size(px(100.), px(400.)),
        });
        let held = Bounds::new(point(px(0.), px(70.)), size(px(100.), px(400.)));
        page.dom = vec![scroller, element("div", held, Some(0))];
        let (far, most) = super::scroll_of(&page, 0).unwrap();
        assert_eq!((far.y, most.y), (px(0.), px(230.)));
    }

    /// `getByTitle` finds an element with no node by the `title` the CSS engine drew it with, as the web finds
    /// what shows the browser's tooltip.
    #[test]
    fn a_title_is_found_on_an_element_with_no_node() {
        let mut page = Page::default();
        let mut path = element("span", Bounds::default(), None);
        path.attrs = vec![("title".into(), "docs/releases/notes.md".into())];
        page.dom = vec![element("div", Bounds::default(), None), path];
        let target = crate::plays::script::Target::read(&serde_json::json!({
            "title": "docs/releases/notes.md"
        }))
        .unwrap();
        let found = super::find(&page, &super::Refs::default(), &target, false).unwrap();
        assert_eq!(
            found,
            super::Found::One(Some(Element::Dom(DomAt {
                key: "span.".into(),
                nth: 0,
                kept: None,
            })))
        );
    }

    /// A row found before it was lifted is the same row once it is, not the next of those that aren't.
    #[test]
    fn an_element_is_the_same_one_as_its_classes_change() {
        let row = |kept: u64, class: &'static str| {
            let mut row = element("li", Bounds::default(), None);
            (row.kept, row.classes) = (Some(kept), vec![class.into()]);
            row
        };
        let mut page = Page::default();
        page.dom = vec![row(1, "item"), row(2, "item")];
        let first = super::dom_at(&page, 0);
        page.dom = vec![row(1, "lifted"), row(2, "item")];
        assert_eq!(super::dom_index(&page, &first), Some(0));
        // What it holds may be kept by its name too: it is still the row.
        let mut held = row(1, "body");
        held.tag = "div".into();
        page.dom = vec![row(1, "lifted"), held, row(2, "item")];
        assert_eq!(super::dom_index(&page, &first), Some(0));
    }

    /// An element whose words are cut with "…" is found once, by its own words: the cut line painted is its own, not
    /// a second thing that says the same.
    #[test]
    fn an_element_cut_short_is_found_once() {
        let mut page = Page::default();
        let mut until = element("span", Bounds::default(), None);
        until.text = "no reset time".into();
        until.lines = 0..1;
        page.dom = vec![until];
        page.blocks = vec![crate::plays::page::Block {
            text: "no reset ti…".into(),
            lines: 0..1,
            bounds: Bounds::default(),
            opacity: 1.,
            node: None,
            layer: 0,
            cut: true,
        }];
        let target =
            crate::plays::script::Target::read(&serde_json::json!({ "text": "no reset time" }))
                .unwrap();
        let found = super::find(&page, &super::Refs::default(), &target, false).unwrap();
        assert_eq!(
            found,
            super::Found::One(Some(Element::Dom(DomAt {
                key: "span.".into(),
                nth: 0,
                kept: None,
            })))
        );
    }

    /// Words painted in capitals by a `text-transform` are their element's, found once by the words it holds; and a
    /// line cut to its "…" alone says nothing a query could find.
    #[test]
    fn capitals_are_their_elements_and_a_bare_ellipsis_says_nothing() {
        let block = |text: &str, lines: std::ops::Range<usize>, cut| crate::plays::page::Block {
            text: text.into(),
            lines,
            bounds: Bounds::default(),
            opacity: 1.,
            node: None,
            layer: 0,
            cut,
        };
        let mut page = Page::default();
        let mut head = element("div", Bounds::default(), None);
        head.text = "Then".into();
        head.lines = 0..1;
        page.dom = vec![head];
        page.blocks = vec![block("THEN", 0..1, false), block("…", 1..2, true)];
        let target =
            crate::plays::script::Target::read(&serde_json::json!({ "text": "Then" })).unwrap();
        let found = super::find(&page, &super::Refs::default(), &target, false).unwrap();
        assert_eq!(
            found,
            super::Found::One(Some(Element::Dom(DomAt {
                key: "div.".into(),
                nth: 0,
                kept: None,
            })))
        );
    }

    /// `getByText` finds an element by its own words, as Testing Library does: a span set in a sentence (`<p>Fixed in
    /// <code>6c3783c</code></p>`) by its words, and neither the sentence by the span's words nor by all of them.
    #[test]
    fn an_element_is_found_by_its_own_words() {
        let mut page = Page::default();
        let mut sentence = element("p", Bounds::default(), None);
        sentence.text = "Fixed in ".into();
        sentence.spans = vec![althar_kit::observe::DomSpan {
            tag: "code".into(),
            text: "6c3783c".into(),
            ..Default::default()
        }];
        page.dom = crate::plays::page::with_spans(&[sentence]);
        let find = |words: &str| {
            let target =
                crate::plays::script::Target::read(&serde_json::json!({ "text": words })).unwrap();
            super::find(&page, &super::Refs::default(), &target, true).unwrap()
        };
        assert_eq!(
            find("6c3783c"),
            super::Found::One(Some(Element::Dom(DomAt {
                key: "code.".into(),
                nth: 0,
                kept: None,
            })))
        );
        assert_eq!(
            find("Fixed in"),
            super::Found::One(Some(Element::Dom(DomAt {
                key: "p.".into(),
                nth: 0,
                kept: None,
            })))
        );
        assert_eq!(find("Fixed in 6c3783c"), super::Found::One(None));
    }

    /// `parentElement`, `previousElementSibling` and `children` walk the CSS engine's elements: from one a selector
    /// found, to the element holding it and the ones beside it.
    #[test]
    fn a_walk_goes_to_the_parent_and_the_siblings() {
        let mut page = Page::default();
        page.dom = vec![
            element("figure", Bounds::default(), None),
            element("button", Bounds::default(), Some(0)),
            element("img", Bounds::default(), Some(0)),
        ];
        let find = |json: serde_json::Value| {
            let target = crate::plays::script::Target::read(&json).unwrap();
            super::find(&page, &super::Refs::default(), &target, true).unwrap()
        };
        let dom = |key: &str| {
            super::Found::One(Some(Element::Dom(DomAt {
                key: key.into(),
                nth: 0,
                kept: None,
            })))
        };
        assert_eq!(
            find(serde_json::json!({ "walk": "parent", "of": { "selector": "img" } })),
            dom("figure.")
        );
        assert_eq!(
            find(serde_json::json!({ "walk": "previous", "of": { "selector": "img" } })),
            dom("button.")
        );
        assert_eq!(
            find(serde_json::json!({ "walk": "next", "of": { "selector": "img" } })),
            super::Found::One(None)
        );
        match find(
            serde_json::json!({ "walk": "children", "of": { "selector": "figure" }, "all": true }),
        ) {
            super::Found::Many(children) => assert_eq!(children.len(), 2),
            other => panic!("{other:?}"),
        }
    }

    /// A scroller 100 wide holding a row 250 wide, laid out whole: what it holds runs 250 from its left.
    #[test]
    fn what_an_element_holds_runs_past_its_box() {
        let mut page = Page::default();
        page.dom = vec![
            element(
                "div",
                Bounds::new(point(px(10.), px(0.)), size(px(100.), px(20.))),
                None,
            ),
            element(
                "span",
                Bounds::new(point(px(10.), px(0.)), size(px(250.), px(20.))),
                Some(0),
            ),
        ];
        let scroller = Element::Dom(DomAt {
            key: "div.".into(),
            nth: 0,
            kept: None,
        });
        let runs = extent(&page, &scroller).expect("it holds the row");
        assert_eq!(runs.right() - px(10.), px(250.));
        let row = Element::Dom(DomAt {
            key: "span.".into(),
            nth: 0,
            kept: None,
        });
        assert_eq!(extent(&page, &row), None);
    }
}
