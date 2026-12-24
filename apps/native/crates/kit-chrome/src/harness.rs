//! What this area's tests draw in: the kit's harness ([`althar_kit::harness`]), and what the bar's tests press, type and
//! read of a window as a person does.

use std::time::Duration;

use althar_kit::observe;
use gpui_kit::{
    AnyElement, App, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, Window,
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

/// What was shutting is gone: the frame its exit ends in still has it, clear and out of the pointer's reach, as a
/// browser's does, and the next is without it.
pub(crate) fn shut(cx: &mut VisualTestContext) {
    after(althar_tokens::EXIT, cx);
    after(Duration::from_millis(16), cx);
}

/// The pointer moved to `at`, and the frame after it.
pub(crate) fn hover(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    frame(cx);
}

/// The lines of text the last frame painted, in order.
pub(crate) fn texts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, _| {
        observe::painted_text(window)
            .into_iter()
            .map(|line| line.text.to_string())
            .collect()
    })
}
