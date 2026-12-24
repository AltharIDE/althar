//! A node drawn: text as text, an HTML element by the gallery, a component by what its area registered, a story's
//! own component by its builder or its first render. Drawn as its parent is laid out ([`Drawn`]), so what it reads of
//! the window (the type it inherits, what is forced on it) is what is there.

use althar_kit::{css, slot::Slotted};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div, px,
    rgb,
};

use super::Scope;
use super::{
    Props, html,
    props::{Node, What},
    registry::registry,
    scope::Content,
};
use crate::data::{Element, ElementKind, Value};

/// A node, drawn when it is laid out.
#[derive(IntoElement)]
pub struct Drawn(pub Node);

impl RenderOnce for Drawn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        draw(&self.0, None, window, cx)
    }
}

/// A node drawn with what a part puts on it ([`SlotNode`](super::SlotNode)): an HTML element takes it on itself.
#[derive(IntoElement)]
pub struct DrawnSlotted(pub Node, pub Slotted);

impl RenderOnce for DrawnSlotted {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        draw(&self.0, Some(self.1), window, cx)
    }
}

/// `node`, with what a slot puts on it where it is an HTML element.
pub fn draw(
    node: &Node,
    slotted: Option<Slotted>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let at = &node.at;
    let value = match &node.what {
        What::Story => {
            let drawing = at.drawing().clone();
            return match &drawing.content {
                Content::Drawn(build) => build(
                    &Props::new(&drawing.args, at.with_placed(false)),
                    window,
                    cx,
                ),
                Content::Tree(_) => missing(format!("the story {}", drawing.id)),
            };
        }
        What::Value(value) => value,
    };
    match value {
        Value::String(_) | Value::Number(_) => {
            let text = node.text().unwrap_or_default();
            let text: SharedString = match at.case() {
                Some(case) => case.of(&text),
                None => text,
            };
            text.into_any_element()
        }
        Value::Element(element) => {
            let drawn = match &element.kind {
                ElementKind::Html => html::draw(element, at, slotted, window),
                ElementKind::Component(module) => {
                    // A component with a root of its own takes what its parent's class says; a provider draws none.
                    let said = at
                        .attr(html::WITHIN)
                        .filter(|said| !said.is_empty() && !element.name.ends_with("Provider"));
                    let mut placed = at.with_placed(false);
                    if said.is_some() {
                        placed = placed.with_attr(html::WITHIN.into(), "".into());
                    }
                    match registry().component_of(module, &element.name) {
                        // What it is given, it lays out itself.
                        Some(build) => {
                            let drawn = build(&Props::new(&element.props, placed), window, cx);
                            match said {
                                Some(said) => html::within(drawn, &said, at),
                                None => drawn,
                            }
                        }
                        None => missing(format!("{} ({module})", element.name)),
                    }
                }
                ElementKind::Local(_) => local(element, at, window, cx),
            };
            match at.placed() || !html::inline_level(element, at) || css::el::is_item() {
                true => drawn,
                // Inline-level where a component lays it out as GPUI does, which stretches a block's children: in a
                // line of its own, as wide as it is, as CSS lays an inline-level box in a block.
                false => html::placing(element, at, window)
                    .child(drawn)
                    .into_any_element(),
            }
        }
        Value::Thrown(thrown) => missing(format!("a render that threw: {thrown}")),
        _ => div().into_any_element(),
    }
}

/// A story's own component: by its builder, or as its first render.
fn local(element: &Element, at: &Scope, window: &mut Window, cx: &mut App) -> AnyElement {
    let file = at.drawing().file.clone();
    let ElementKind::Local(renders) = &element.kind else {
        return div().into_any_element();
    };
    match (registry().local_of(&file, &element.name), renders) {
        (Some(build), _) => build(
            &Props::new(&element.props, at.with_placed(false)).rendering(renders.as_ref()),
            window,
            cx,
        ),
        (None, Some(renders)) => {
            let nodes = Node::flatten(renders, &at.child(&*element.name));
            // What it renders inline-level (a menu's trigger button) is as wide as it is, as in a line.
            let inline = nodes.len() == 1 && nodes[0].element().is_some_and(super::html::is_inline);
            match nodes.len() {
                1 if inline => nodes
                    .into_iter()
                    .next()
                    .map(|node| div().flex().child(node).into_any_element()),
                1 => nodes.into_iter().next().map(IntoElement::into_any_element),
                // Several, as a fragment: in a line where each is inline-level, else one under another, as a block
                // has them.
                _ => {
                    let inline = nodes
                        .iter()
                        .all(|node| node.element().is_none_or(super::html::is_inline));
                    Some(match inline {
                        true => div().flex().children(nodes).into_any_element(),
                        // One that is inline-level among blocks stands in a line of its own.
                        false => div()
                            .children(nodes.into_iter().map(|node| {
                                match node.element().is_some_and(super::html::is_inline) {
                                    true => div().flex().child(node).into_any_element(),
                                    false => node.into_any_element(),
                                }
                            }))
                            .into_any_element(),
                    })
                }
            }
            .unwrap_or_else(|| div().into_any_element())
        }
        (None, None) => missing(format!("{}, a component of {file}", element.name)),
    }
}

/// What can't be drawn, said where it would be: a story that lacks anything isn't captured, so this shows only in a
/// story drawn by hand while it is ported.
pub fn missing(what: String) -> AnyElement {
    div()
        .p(px(2.))
        .border_1()
        .border_color(rgb(0xd00000))
        .text_color(rgb(0xd00000))
        .text_size(px(10.))
        .child(format!("not ported: {what}"))
        .into_any_element()
}
