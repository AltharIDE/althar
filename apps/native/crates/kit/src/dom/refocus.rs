//! Focus given back (`useRefocus`): for a button that something replaces while it is open, like a note form in place
//! of Ask for changes. When `open` turns false and focus went with what closed (nothing in the window has it), focus
//! goes back to the button: a keyboard user carries on from where they were, and whatever listens for keys in the
//! panel around it still hears them.

use gpui_kit::{App, ElementId, FocusHandle, Window};

/// Gives `button` focus back as `open` turns false, where focus went with what closed. Called each render with whether
/// what replaces the button is open, keyed by `id` in the place that draws it.
pub fn refocus(
    id: impl Into<ElementId>,
    open: bool,
    button: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let was = window.use_keyed_state(id.into(), cx, |_, _| open);
    let closed = was.update(cx, |was, _| std::mem::replace(was, open)) && !open;
    if closed && window.focused(cx).is_none() {
        window.focus(button, cx);
    }
}
