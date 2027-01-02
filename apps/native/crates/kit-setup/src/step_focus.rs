//! The focus of a part that goes step by step: a step that replaces what had the focus gives it to the part, which says
//! where it is, as the web's effects do (`if (document.activeElement === document.body) ref.current.focus()`).

use althar_kit::dom::{focus_in_view, takes_lost_focus};
use gpui_kit::{App, ElementId, FocusHandle, Window};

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
    let id = id.into();
    let drawn = window.use_keyed_state(id.clone(), cx, |_, _| None::<S>);
    let stepped = match drawn.read(cx) {
        Some(was) if *was == step => Stepped::Stayed,
        Some(_) => Stepped::Replaced,
        None => Stepped::Opened,
    };
    if stepped != Stepped::Stayed {
        drawn.update(cx, |drawn, _| *drawn = Some(step));
    }
    let opens = takes && stepped == Stepped::Opened;
    if opens {
        focus_in_view(to, window, cx);
    }
    let moved = stepped != Stepped::Stayed && !opens;
    let opened = stepped == Stepped::Opened;
    takes_lost_focus((id, "lost"), moved, opened, to, window, cx);
    stepped
}
