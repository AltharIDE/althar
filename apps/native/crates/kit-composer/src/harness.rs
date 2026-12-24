//! What this area's tests draw in: the kit's harness ([`althar_kit::harness`]), and what the composer's tests read of a window.

#![allow(dead_code)]

use althar_kit::observe::{self, Dom, Node};
use gpui_kit::{
    AnyElement, App, Modifiers, Pixels, Point, Role, TestAppContext, VisualTestContext, Window,
};

pub(crate) use althar_kit::harness::*;

/// The kit's window, with its lines of text kept: these tests read what a person does.
pub(crate) fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let cx = althar_kit::harness::open(app, draw);
    read(cx);
    cx
}

/// A press at `at`, down and up, and the frame after it.
pub(crate) fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
    // What the press showed for the first time may ask for a frame of its own as it is made (a control's tooltip starts
    // following its button), drawn before the record begins again: read the one after, with nothing left to make.
    frame(cx);
}

/// The lines of text the last frame painted, in the order they were painted.
pub(crate) fn lines(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| {
        observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// The words painted inside a node: its lines, joined.
pub(crate) fn words_of(node: &Node, cx: &mut VisualTestContext) -> String {
    let painted = cx.update(|window, _| observe::painted_text(window));
    painted[node.lines.clone()]
        .iter()
        .map(|line| line.text.to_string())
        .collect::<Vec<_>>()
        .join("")
}

/// The nodes of the last frame with the role `role`.
pub(crate) fn with_role(role: Role, cx: &mut VisualTestContext) -> Vec<Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .collect()
}

/// The elements the kit's CSS engine drew in the last frame, as the web's elements they stand for: what a web test's
/// `querySelector` finds, each with its classes, its attributes and its inline style.
pub(crate) fn dom(cx: &mut VisualTestContext) -> Vec<Dom> {
    cx.update(|window, _| observe::dom(window))
}

/// Those of the last frame's elements with the class `class`, as its module names it.
pub(crate) fn classed(class: &str, cx: &mut VisualTestContext) -> Vec<Dom> {
    dom(cx)
        .into_iter()
        .filter(|one| one.classes.iter().any(|name| name.as_ref() == class))
        .collect()
}

/// Those of the last frame's elements that carry the attribute `name`.
pub(crate) fn with_attr(name: &str, cx: &mut VisualTestContext) -> Vec<Dom> {
    dom(cx)
        .into_iter()
        .filter(|one| one.attrs.iter().any(|(attr, _)| attr.as_ref() == name))
        .collect()
}

/// The words painted inside an element: its lines, joined.
pub(crate) fn text_of(one: &Dom, cx: &mut VisualTestContext) -> String {
    let painted = cx.update(|window, _| observe::painted_text(window));
    painted[one.lines.clone()]
        .iter()
        .map(|line| line.text.to_string())
        .collect::<Vec<_>>()
        .join("")
}
