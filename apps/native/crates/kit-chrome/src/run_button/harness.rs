//! What the task group's tests draw in (`run_button`, `task_menu`, `task_waits`, `task_header`, `task_parts`): the area's
//! harness, settled after each thing done, as what these open takes the focus and shows a moment later.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{AnyElement, App, Modifiers, Role, TestAppContext, VisualTestContext, Window};

pub(crate) use crate::harness::*;

/// The area's window, settled.
pub(crate) fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let cx = crate::harness::open(app, draw);
    settle(cx);
    cx
}

/// Lets what a frame put off run (focus moving as an overlay opens), and draws again.
pub(crate) fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        frame(cx);
    }
    cx.executor().advance_clock(Duration::from_millis(1000));
    cx.run_until_parked();
    frame(cx);
}

/// Keys pressed and let go, as `"tab"`, `"enter space"`, settled after.
pub(crate) fn keys(keys: &str, cx: &mut VisualTestContext) {
    crate::harness::keys(keys, cx);
    settle(cx);
}

/// Words typed where focus is.
pub(crate) fn type_in(words: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(words);
    frame(cx);
    settle(cx);
}

/// Whether a node with `role` named `name` was drawn.
pub(crate) fn has(cx: &mut VisualTestContext, role: Role, name: &str) -> bool {
    nodes(cx)
        .iter()
        .any(|node| node.node.role() == role && node.node.label() == Some(name))
}

/// Presses the node with `role` named `name`: down and up in its middle, and the frames after.
pub(crate) fn press(cx: &mut VisualTestContext, role: Role, name: &str) {
    let at = middle(&node(cx, role, name));
    cx.simulate_click(at, Modifiers::none());
    frame(cx);
    settle(cx);
}

/// What a handler was called with, in order.
#[derive(Clone, Default)]
pub(crate) struct Calls(Rc<RefCell<Vec<String>>>);

impl Calls {
    pub(crate) fn push(&self, call: impl Into<String>) {
        self.0.borrow_mut().push(call.into());
    }

    pub(crate) fn get(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}
