//! A scroller kept at its bottom while what is in it grows (`useStickToBottom`), as a thread is while an answer streams
//! in, unless the reader has scrolled away from the bottom. `slack` is how far from the bottom still counts as at it.
//! Only a move up leaves the bottom: a scroller moves down on its own as content above it changes. It says whether it
//! is at the bottom, so a host can offer a way down (JumpToLatest), and gives the way down ([`Stick::to_bottom`]).
//!
//! The web hears the scroller's scrolls and its content's resizes; GPUI's `ScrollHandle` says where it is scrolled and
//! how far it can go as the place draws it, so [`stick_to_bottom`] reads both each render: a move up since the last
//! leaves the bottom, one within `slack` of it comes back, and while it is at the bottom, more to scroll is scrolled
//! to. A thread drawn in part (`ListState`) follows its own bottom ([`super::virtual_thread`]).

use gpui_kit::{App, ElementId, Entity, Pixels, ScrollHandle, Window, px};

/// How far from the bottom still counts as at it, by default.
pub const SLACK: Pixels = px(90.);

#[derive(Clone, Copy, Debug)]
struct Pinned {
    pinned: bool,
    last: Pixels,
    /// How far down it could go as it was last drawn.
    end: Pixels,
}

/// Whether a scroller is at its bottom, and the way down.
#[derive(Clone, Debug)]
pub struct Stick {
    pub at_bottom: bool,
    handle: ScrollHandle,
    /// Held from the draw: a press can't look its state up by its key.
    state: Entity<Pinned>,
}

/// Keeps the scroller of `handle` at its bottom, keyed by `id` in the place that draws it. Call it each render.
pub fn stick_to_bottom(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    slack: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Stick {
    let state = window.use_keyed_state(id, cx, |_, _| Pinned {
        pinned: true,
        last: px(0.),
        end: px(0.),
    });
    // How far down it is scrolled, and how far it can go: GPUI's offset grows negative downwards.
    let (top, end) = (-handle.offset().y, handle.max_offset().y);
    let pinned = state.update(cx, |state, _| {
        if end - top < slack {
            state.pinned = true;
        } else if top < state.last {
            state.pinned = false;
        }
        // Only what is inside growing moves it: a little way up from the bottom, the reader stays where they went, though
        // the bottom is followed still from there.
        let grew = std::mem::replace(&mut state.end, end) != end;
        if state.pinned && grew && top < end {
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
        state,
    }
}

impl Stick {
    /// To the bottom, at once (a smooth scroll reports places short of the bottom on its way, which would unpin it).
    pub fn to_bottom(&self, window: &mut Window, cx: &mut App) {
        self.state.update(cx, |state, _| state.pinned = true);
        self.handle.scroll_to_bottom();
        window.refresh();
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        InteractiveElement as _, IntoElement as _, ParentElement as _, ScrollHandle,
        StatefulInteractiveElement as _, Styled as _, div, point, px,
    };

    use super::stick_to_bottom;
    use crate::harness::{app, click, frame, inside, open};

    /// The way down is pressed long after it was drawn, out of any draw.
    #[test]
    fn a_press_goes_back_to_the_bottom() {
        let scroll = ScrollHandle::new();
        let mut app = app();
        let handle = scroll.clone();
        let cx = open(&mut app, move |window, cx| {
            let stick = stick_to_bottom("stick", &handle, px(12.), window, cx);
            let down = stick.clone();
            div()
                .child(
                    div()
                        .id("down")
                        .size(px(20.))
                        .on_click(move |_, window, cx| down.to_bottom(window, cx)),
                )
                .child(
                    div()
                        .id("scroller")
                        .h(px(100.))
                        .overflow_y_scroll()
                        .track_scroll(&handle)
                        .child(div().h(px(500.))),
                )
                .into_any_element()
        });
        frame(cx);
        assert_eq!(scroll.offset().y, px(-400.));
        scroll.set_offset(point(px(0.), px(-100.)));
        cx.update(|window, _| window.refresh());
        frame(cx);
        assert_eq!(
            scroll.offset().y,
            px(-100.),
            "the reader stays where they went"
        );
        click(inside(5., 5.), cx);
        frame(cx);
        assert_eq!(scroll.offset().y, px(-400.));
    }

    /// A trackpad's scroll is a few px at a time: each stands, though the bottom is near enough to be followed as more
    /// comes in.
    #[test]
    fn a_little_way_up_stands_until_more_comes_in() {
        let scroll = ScrollHandle::new();
        let tall = std::rc::Rc::new(std::cell::Cell::new(500.));
        let mut app = app();
        let (handle, height) = (scroll.clone(), tall.clone());
        let cx = open(&mut app, move |window, cx| {
            stick_to_bottom("stick", &handle, super::SLACK, window, cx);
            div()
                .id("scroller")
                .h(px(100.))
                .overflow_y_scroll()
                .track_scroll(&handle)
                .child(div().h(px(height.get())))
                .into_any_element()
        });
        (0..2).for_each(|_| frame(cx));
        assert_eq!(scroll.offset().y, px(-400.));
        for up in [397., 394., 350.] {
            scroll.set_offset(point(px(0.), px(-up)));
            (0..3).for_each(|_| frame(cx));
            assert_eq!(scroll.offset().y, px(-up));
        }
        tall.set(540.);
        (0..3).for_each(|_| frame(cx));
        assert_eq!(scroll.offset().y, px(-440.));
    }

    /// A turn's work folding up moves the scroller up of its own, which isn't the reader leaving: what comes next is
    /// followed still.
    #[test]
    fn what_folds_up_is_not_the_reader_going() {
        let scroll = ScrollHandle::new();
        let tall = std::rc::Rc::new(std::cell::Cell::new(900.));
        let mut app = app();
        let (handle, height) = (scroll.clone(), tall.clone());
        let cx = open(&mut app, move |window, cx| {
            stick_to_bottom("stick", &handle, super::SLACK, window, cx);
            div()
                .id("scroller")
                .h(px(100.))
                .overflow_y_scroll()
                .track_scroll(&handle)
                .child(div().h(px(height.get())))
                .into_any_element()
        });
        (0..2).for_each(|_| frame(cx));
        // Folded and grown again with one frame between, then with several.
        for (to, frames) in [(300., 1), (800., 1), (200., 1), (90., 1), (700., 3)] {
            tall.set(to);
            (0..frames).for_each(|_| frame(cx));
        }
        assert_eq!(scroll.offset().y, px(-600.));
    }
}
