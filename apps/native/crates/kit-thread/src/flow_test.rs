//! What the tests of the thread's flow draw in: the kit's harness ([`althar_kit::harness`]), and what they press and read.

use std::time::Duration;

use althar_kit::observe::{self, Node};
use gpui_kit::{Role, VisualTestContext};

pub(crate) use althar_kit::harness::*;

/// The node with `role` whose name is `name`, where the last frame drew one.
pub(crate) fn named(role: Role, name: &str, cx: &mut VisualTestContext) -> Option<Node> {
    nodes(cx)
        .into_iter()
        .find(|node| node.node.role() == role && node.node.label() == Some(name))
}

/// The names of every node with `role` the last frame drew, in order.
pub(crate) fn names(role: Role, cx: &mut VisualTestContext) -> Vec<String> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .map(|node| node.node.label().unwrap_or_default().to_owned())
        .collect()
}

/// A press in the middle of the node with `role` named `name`, and the frames its fold takes to open.
pub(crate) fn press(role: Role, name: &str, cx: &mut VisualTestContext) {
    let at = named(role, name, cx)
        .unwrap_or_else(|| panic!("a {role:?} named {name:?}, among {:?}", names(role, cx)))
        .bounds
        .center();
    click(at, cx);
    after(Duration::from_millis(600), cx);
}

/// The lines of text the window paints.
pub(crate) fn texts(cx: &mut VisualTestContext) -> Vec<String> {
    read(cx);
    cx.update(|window, _| {
        observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// Whether any painted line says `words`.
pub(crate) fn says(words: &str, cx: &mut VisualTestContext) -> bool {
    texts(cx).iter().any(|line| line.contains(words))
}

/// A model, as the fixtures' Opus is.
pub(crate) fn opus() -> althar_kit::primitives::ModelInfo {
    althar_kit::primitives::ModelInfo {
        id: "claude-opus-5".into(),
        name: "Claude Opus 5".into(),
        short: "Opus 5".into(),
        ..Default::default()
    }
}

/// Whether a node is checked or on (`toBeChecked`, `aria-checked="true"`).
pub(crate) fn checked(node: &Node) -> bool {
    format!("{:?}", node.node.toggled()).contains("True")
}

/// The node with `role` whose name starts with `start` and holds `inside`, where the last frame drew one: a regexp
/// name's `^start.*inside`.
pub(crate) fn named_like(
    role: Role,
    start: &str,
    inside: &str,
    cx: &mut VisualTestContext,
) -> Option<Node> {
    nodes(cx).into_iter().find(|node| {
        node.node.role() == role
            && node
                .node
                .label()
                .is_some_and(|label| label.starts_with(start) && label.contains(inside))
    })
}
