//! A scroller kept at its bottom while what is in it grows (`useStickToBottom`), as a thread is while an answer streams
//! in, unless the reader has scrolled away from the bottom. `slack` is how far from the bottom still counts as at it.
//! Only a move up leaves the bottom: a scroller moves down on its own as content above it changes. It says whether it
//! is at the bottom, so a host can offer a way down (JumpToLatest), and gives the way down ([`Stick::to_bottom`]).
//!
//! The web hears the scroller's scrolls and its content's resizes; GPUI's `ScrollHandle` says where it is scrolled and
//! how far it can go as the place draws it, so [`stick_to_bottom`] reads both each render: a move up since the last
//! leaves the bottom, one within `slack` of it comes back, and while it is at the bottom, more to scroll is scrolled
//! to. A thread drawn in part (`ListState`) follows its own bottom ([`super::virtual_thread`]).

use gpui_kit::{App, ElementId, Pixels, ScrollHandle, Window, px};

/// How far from the bottom still counts as at it, by default.
pub const SLACK: Pixels = px(90.);

#[derive(Clone, Copy, Debug)]
struct Pinned {
    pinned: bool,
    last: Pixels,
}

/// Whether a scroller is at its bottom, and the way down.
#[derive(Clone, Debug)]
pub struct Stick {
    pub at_bottom: bool,
    handle: ScrollHandle,
    id: ElementId,
}

/// Keeps the scroller of `handle` at its bottom, keyed by `id` in the place that draws it. Call it each render.
pub fn stick_to_bottom(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    slack: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Stick {
    let id = id.into();
    let state = window.use_keyed_state(id.clone(), cx, |_, _| Pinned {
        pinned: true,
        last: px(0.),
    });
    // How far down it is scrolled, and how far it can go: GPUI's offset grows negative downwards.
    let (top, end) = (-handle.offset().y, handle.max_offset().y);
    let pinned = state.update(cx, |state, _| {
        if end - top < slack {
            state.pinned = true;
        } else if top < state.last {
            state.pinned = false;
        }
        if state.pinned && top < end {
            handle.scroll_to_bottom();
            state.last = end;
        } else {
            state.last = top;
        }
        state.pinned
    });
    Stick {
        at_bottom: pinned,
        handle: handle.clone(),
        id,
    }
}

impl Stick {
    /// To the bottom, at once (a smooth scroll reports places short of the bottom on its way, which would unpin it).
    pub fn to_bottom(&self, window: &mut Window, cx: &mut App) {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| Pinned {
            pinned: true,
            last: px(0.),
        });
        state.update(cx, |state, _| state.pinned = true);
        self.handle.scroll_to_bottom();
        window.refresh();
    }
}
