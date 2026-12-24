//! Focus given back (`useRefocus`): for a button that something replaces while it is open, like a note form in place
//! of Ask for changes. When `open` turns false and focus went with what closed (nothing in the window has it), focus
//! goes back to the button: a keyboard user carries on from where they were, and whatever listens for keys in the
//! panel around it still hears them.
//!
//! The web asks, in an effect, whether focus is on the page's body. Here what was pressed and taken away holds focus
//! until the frame without it is drawn, so what finds focus held waits for that frame to say it is lost, and for no
//! longer.

use gpui_kit::{App, ElementId, FocusHandle, Subscription, Window};

/// Whether what was drawn this frame still waits to hear that focus went with what it replaced.
#[derive(Default)]
struct Waiting {
    moved: bool,
    /// Hears, from when it is first drawn, that nothing has the focus any more.
    lost: Option<Subscription>,
}

/// Gives `to` the focus where `moved` says what may have had it was just taken away, and nothing else has it. Called each
/// render, keyed by `id` in the place that draws it.
pub fn takes_lost_focus(
    id: impl Into<ElementId>,
    moved: bool,
    to: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let waiting = window.use_keyed_state(id.into(), cx, |_, _| Waiting::default());
    // Heard from the first, as what starts listening in a frame doesn't hear that one lose its focus.
    if waiting.read(cx).lost.is_none() {
        let part = to.clone();
        waiting.update(cx, |waiting, cx| {
            waiting.lost = Some(cx.on_focus_lost(window, move |waiting, window, cx| {
                if std::mem::take(&mut waiting.moved) {
                    part.focus(window, cx);
                }
            }));
        });
    }
    if !moved {
        return;
    }
    if !window.focus_stands() {
        return to.focus(window, cx);
    }
    waiting.update(cx, |waiting, _| waiting.moved = true);
    window.defer(cx, move |_, cx| {
        waiting.update(cx, |waiting, _| waiting.moved = false);
    });
}

/// Gives `button` focus back as `open` turns false, where focus went with what closed. Called each render with whether
/// what replaces the button is open, keyed by `id` in the place that draws it.
pub fn refocus(
    id: impl Into<ElementId>,
    open: bool,
    button: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let id = id.into();
    let was = window.use_keyed_state(id.clone(), cx, |_, _| open);
    let closed = was.update(cx, |was, _| std::mem::replace(was, open)) && !open;
    takes_lost_focus((id, "lost"), closed, button, window, cx);
}
