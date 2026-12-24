//! The focus of a part that goes step by step: a step that replaces what had the focus gives it to the part, which says
//! where it is, as the web's effects do (`if (document.activeElement === document.body) ref.current.focus()`).
//!
//! The web asks, as the step changes, whether focus is on nothing. Here what was pressed and taken away holds focus
//! until the frame without it is drawn, so a step that finds focus held waits for that frame to say it is lost, and for
//! no longer.

use gpui_kit::{App, ElementId, FocusHandle, Subscription, Window};

/// The step as last drawn, and whether one drawn this frame still waits to hear that focus went with what it replaced.
struct Walk<S> {
    step: Option<S>,
    moved: bool,
    lost: Option<Subscription>,
}

/// What came of the step drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stepped {
    /// The first of them: the part has just opened.
    Opened,
    /// It took the place of another.
    Replaced,
    /// It is the one that was drawn before.
    Stayed,
}

/// Gives `to` the focus as `step` is another than was drawn before and what had it is gone; as the part opens,
/// whatever has it, where it `takes` it then.
pub(crate) fn follows_steps<S: PartialEq + 'static>(
    id: impl Into<ElementId>,
    step: S,
    takes: bool,
    to: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Stepped {
    let walk = window.use_keyed_state(id, cx, |_, _| Walk::<S> {
        step: None,
        moved: false,
        lost: None,
    });
    let stepped = match &walk.read(cx).step {
        Some(was) if *was == step => return Stepped::Stayed,
        Some(_) => Stepped::Replaced,
        None => Stepped::Opened,
    };
    let now = !window.focus_stands() || (takes && stepped == Stepped::Opened);
    let part = to.clone();
    walk.update(cx, |walk, cx| {
        walk.step = Some(step);
        walk.moved = !now;
        if walk.lost.is_none() {
            walk.lost = Some(cx.on_focus_lost(window, move |walk, window, cx| {
                if std::mem::take(&mut walk.moved) {
                    part.focus(window, cx);
                }
            }));
        }
    });
    if now {
        to.focus(window, cx);
    } else {
        window.defer(cx, move |_, cx| {
            walk.update(cx, |walk, _| walk.moved = false);
        });
    }
    stepped
}
