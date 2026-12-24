//! What this area's tests draw in: the kit's harness ([`althar_kit::harness`]), and what a thread's tests press, type and
//! read of a window as a person does.

use std::time::Duration;

use althar_kit::observe::{self, Node};
use gpui_kit::{
    AnyElement, App, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, Role, TestAppContext,
    VisualTestContext, Window,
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

/// The parts with the role `role` named `name`, in the order they were drawn.
pub(crate) fn all(role: Role, name: &str, cx: &mut VisualTestContext) -> Vec<Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role && node.node.label() == Some(name))
        .collect()
}

pub(crate) fn find(role: Role, name: &str, cx: &mut VisualTestContext) -> Option<Node> {
    all(role, name, cx).into_iter().next()
}

pub(crate) fn node(role: Role, name: &str, cx: &mut VisualTestContext) -> Node {
    find(role, name, cx).unwrap_or_else(|| panic!("no {role:?} named {name:?}"))
}

/// A press on `node`, down and up, and the frames after it: what it opens has been placed and has settled.
pub(crate) fn press_on(node: &Node, cx: &mut VisualTestContext) {
    cx.simulate_click(node.bounds.center(), Modifiers::none());
    frame(cx);
    after(Duration::from_millis(400), cx);
}

/// A press on the first part with the role `role` named `name`.
pub(crate) fn press(role: Role, name: &str, cx: &mut VisualTestContext) {
    let node = node(role, name, cx);
    press_on(&node, cx);
}

/// A key pressed and let go, as `"escape"` or `"enter"`.
pub(crate) fn key(key: &str, cx: &mut VisualTestContext) {
    let keystroke =
        cx.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
    after(Duration::from_millis(400), cx);
}

/// Words typed where focus is, a character at a time.
pub(crate) fn type_words(words: &str, cx: &mut VisualTestContext) {
    for letter in words.chars() {
        let key = match letter {
            ' ' => "space".to_string(),
            letter => letter.to_string(),
        };
        cx.simulate_keystrokes(&key);
        frame(cx);
    }
}

/// Whether the last frame painted a line that has `words`.
pub(crate) fn says(words: &str, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| {
        observe::painted_text(window)
            .into_iter()
            .any(|line| line.text.contains(words))
    })
}

/// The words painted inside `node`, its lines put end to end as a page's `textContent` has them.
pub(crate) fn text_of(node: &Node, cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| {
        observe::painted_text(window)[node.lines.clone()]
            .iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// Every word the last frame painted, its lines joined by a space: what `says` can't find where a sentence wraps.
pub(crate) fn page(cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| {
        observe::painted_text(window)
            .iter()
            .map(|line| line.text.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// The parts with the role `role`, whatever their names, in the order they were drawn.
pub(crate) fn with_role(role: Role, cx: &mut VisualTestContext) -> Vec<Node> {
    nodes(cx)
        .into_iter()
        .filter(|node| node.node.role() == role)
        .collect()
}

/// What the kit's CSS engine said `node`'s attribute `name` is, as `aria-busy`.
pub(crate) fn attr(node: &Node, name: &str) -> Option<String> {
    node.said.as_ref().and_then(|said| {
        said.attrs
            .iter()
            .find(|(key, _)| key.as_ref() == name)
            .map(|(_, value)| value.to_string())
    })
}

/// Every word the last frame painted, its lines put end to end, as a page's `textContent` has them.
pub(crate) fn content(cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| {
        observe::painted_text(window)
            .iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}

/// A key still held down, as it repeats: its press again, with no letting go.
pub(crate) fn held_key(key: &str, cx: &mut VisualTestContext) {
    let keystroke =
        cx.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
    cx.simulate_event(KeyDownEvent {
        keystroke,
        is_held: true,
        prefer_character_input: false,
    });
    frame(cx);
    after(Duration::from_millis(400), cx);
}

/// Whether what has focus was drawn in the last frame: focus left with a part that has gone is on nothing.
pub(crate) fn focus_drawn(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window
            .focused(cx)
            .is_some_and(|focus| focus.is_rendered(window))
    })
}
