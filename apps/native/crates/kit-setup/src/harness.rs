//! What this area's tests draw in: the kit's harness ([`althar_kit::harness`]), and what the setup's tests read and press.

#![allow(dead_code)]

use althar_kit::observe::{self, Node};
use gpui_kit::{Modifiers, Pixels, Point, Role, VisualTestContext};

pub(crate) use althar_kit::harness::*;

/// The pointer to `at`, as it always comes to what it presses, with what shows as it is there; then a press, down and up,
/// and the frame after it.
pub(crate) fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    frame(cx);
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
}

/// Every line the next frame paints, joined: the words a person would read on the window.
pub(crate) fn painted(cx: &mut VisualTestContext) -> String {
    read(cx);
    cx.update(|window, _| {
        observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// The nodes of a role, in the order drawn.
pub(crate) fn of_role(cx: &mut VisualTestContext, role: Role) -> Vec<Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .collect()
}

/// The node of a role with exactly this name, as the web's `getByRole` finds it, where there is one.
pub(crate) fn named(cx: &mut VisualTestContext, role: Role, name: &str) -> Option<Node> {
    of_role(cx, role)
        .into_iter()
        .find(|node| node.node.label() == Some(name))
}

/// A press in the middle of the button of this name, and the frames what it does takes to show.
pub(crate) fn press(name: &str, cx: &mut VisualTestContext) {
    let button =
        named(cx, Role::Button, name).unwrap_or_else(|| panic!("no button named {name:?}"));
    click(button.bounds.center(), cx);
    frame(cx);
    frame(cx);
}
