//! Focus given back (`useRefocus`): for a button that something replaces while it is open, like a note form in place
//! of Ask for changes. When `open` turns false and focus went with what closed (nothing in the window has it), focus
//! goes back to the button: a keyboard user carries on from where they were, and whatever listens for keys in the
//! panel around it still hears them.
//!
//! The web asks, in an effect, whether focus is on the page's body. Here what was pressed and taken away holds focus
//! until the frame without it is drawn, so what finds focus held waits for that frame to say it is lost, and for no
//! longer.

use std::time::{Duration, Instant};

use gpui_kit::{App, ElementId, FocusHandle, Subscription, Window};

/// How long what was pressed to open a part may take to go, as a menu fades with the focus in it.
const LEAVING: Duration = Duration::from_millis(400);

/// Gives `to` the focus and scrolls it into view, as a browser's `focus()` does: what this frame draws first, once it is
/// drawn.
pub fn focus_in_view(to: &FocusHandle, window: &mut Window, cx: &mut App) {
    to.focus(window, cx);
    let to = to.clone();
    let shows = move |window: &mut Window, cx: &mut App| {
        if to.is_focused(window) {
            window.reveal_focus(cx);
        }
    };
    window.on_next_frame(shows);
}

/// Whether what was drawn this frame still waits to hear that focus went with what it replaced.
#[derive(Default)]
struct Waiting {
    moved: bool,
    /// Just opened: what had the focus may still be fading until then.
    leaving: Option<Instant>,
    /// Hears, from when it is first drawn, that nothing has the focus any more.
    lost: Option<Subscription>,
}

/// Gives `to` the focus where `moved` says what may have had it was just taken away, and nothing else has it; and where
/// the part `opened`, for as long as what opened it may take to go. Called each render, keyed by `id` in the place that
/// draws it.
pub fn takes_lost_focus(
    id: impl Into<ElementId>,
    moved: bool,
    opened: bool,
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
                let now = cx.background_executor().now();
                let leaving = waiting.leaving.take().is_some_and(|until| now < until);
                if std::mem::take(&mut waiting.moved) || leaving {
                    focus_in_view(&part, window, cx);
                }
            }));
        });
    }
    // What has it already waits for nothing: put down from there, it is let be.
    if opened && !to.is_focused(window) {
        let until = cx.background_executor().now() + LEAVING;
        waiting.update(cx, |waiting, _| waiting.leaving = Some(until));
    }
    if !moved {
        return;
    }
    if !window.focus_stands() {
        waiting.update(cx, |waiting, _| waiting.leaving = None);
        return focus_in_view(to, window, cx);
    }
    waiting.update(cx, |waiting, _| waiting.moved = true);
    let part = to.clone();
    window.defer(cx, move |window, cx| {
        // Not heard where this frame is the first to listen: what it drew says whether the focus still stands.
        let moved = waiting.update(cx, |waiting, _| std::mem::take(&mut waiting.moved));
        if moved && !window.focus_stands() {
            waiting.update(cx, |waiting, _| waiting.leaving = None);
            focus_in_view(&part, window, cx);
        }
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
    takes_lost_focus((id, "lost"), closed, false, button, window, cx);
}
