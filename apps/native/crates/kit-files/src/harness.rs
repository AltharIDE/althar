//! What this area's tests draw in: the kit's harness ([`althar_kit::harness`]), and what the viewer's tests read of a window.

#![allow(dead_code)]

use althar_kit::observe::{self, Node};
use gpui_kit::{
    AnyElement, App, IntoElement as _, Role, TestAppContext, VisualTestContext, Window, div, px,
};

pub(crate) use althar_kit::harness::*;

/// A window showing what `draw` makes, 16 px in from its top-left corner, drawn once.
pub(crate) fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let cx = althar_kit::harness::open(app, draw);
    // As the viewer's readers answer a frame after they are asked.
    frame(cx);
    cx
}

/// Every line of text the window paints, as the last frame drew them.
pub(crate) fn painted(cx: &mut VisualTestContext) -> Vec<String> {
    read(cx);
    cx.update(|window, _| {
        observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// Whether the window paints this text, whole or as a line's part.
pub(crate) fn says(cx: &mut VisualTestContext, text: &str) -> bool {
    painted(cx).iter().any(|line| line.contains(text))
}

/// The node with this role and name, as the last frame drew it.
pub(crate) fn find(cx: &mut VisualTestContext, role: Role, name: &str) -> Option<Node> {
    nodes(cx)
        .into_iter()
        .find(|node| node.node.role() == role && node.node.label() == Some(name))
}

/// The nodes with this role.
pub(crate) fn all(cx: &mut VisualTestContext, role: Role) -> Vec<Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .collect()
}

/// Presses the node with this role and name at its middle: whether there was one.
pub(crate) fn press(cx: &mut VisualTestContext, role: Role, name: &str) -> bool {
    let Some(node) = find(cx, role, name) else {
        return false;
    };
    click(node.bounds.center(), cx);
    cx.run_until_parked();
    frame(cx);
    true
}

/// A box the viewer is shown in, as the side panel gives it.
pub(crate) fn room(child: AnyElement) -> AnyElement {
    use gpui_kit::{ParentElement as _, Styled as _};
    div()
        .w(px(640.))
        .h(px(600.))
        .flex()
        .flex_col()
        .child(child)
        .into_any_element()
}
