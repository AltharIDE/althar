//! More tabs than fit: whether some are before what shows or after it, and keeping the tab with the window in sight.

use gpui_kit::{Entity, IntoElement, Pixels, ScrollHandle, Styled, canvas, point, px};

/// Where the tabs scroll to, when more are open than fit: more before, more after; and what was last kept in sight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct More {
    pub(super) before: bool,
    pub(super) after: bool,
    list: Option<gpui_kit::Bounds<Pixels>>,
    last: Option<gpui_kit::Bounds<Pixels>>,
    first: Option<gpui_kit::Bounds<Pixels>>,
    current: Option<gpui_kit::Bounds<Pixels>>,
    /// What was last kept in sight: the current tab's key and how many tabs there were.
    seen: Option<(u64, usize)>,
}

/// Which box a [`measure`] reads.
#[derive(Clone, Copy)]
pub(super) enum Edge {
    List,
    First,
    Last,
    Current,
}

/// What keeps the tab with the window in sight: the list's scroll, and what it was last kept for.
#[derive(Clone)]
pub(super) struct Kept {
    pub scroll: ScrollHandle,
    pub key: (u64, usize),
}

/// An absolutely placed, empty box over its parent that says where the parent is drawn, so the bar knows whether more
/// tabs are open than fit (`laidOutEnd`), and keeps the tab with the window in sight, clear of the fading edge, by where
/// it is laid out, as the web's effect sets `scrollLeft` when the tab or the number of tabs changes.
pub(super) fn measure(state: Entity<More>, edge: Edge, kept: &Kept) -> impl IntoElement {
    let kept = kept.clone();
    let probe = canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let before = *state.read(cx);
            let mut now = before;
            match edge {
                Edge::List => now.list = Some(bounds),
                Edge::First => now.first = Some(bounds),
                Edge::Last => now.last = Some(bounds),
                Edge::Current => now.current = Some(bounds),
            }
            if let (Some(list), Some(first), Some(last)) = (now.list, now.first, now.last) {
                // The list's padding (`padding-inline: 3px`) is where its first tab starts; its scroll is how far
                // that has moved.
                let pad = 3.;
                let left: f32 = first.left().into();
                // How far the list is scrolled and what of it shows are its scroller's to say: the box measured
                // inside it goes with what it scrolls.
                let _ = list;
                let view = kept.scroll.bounds();
                let scrolled = -f32::from(kept.scroll.offset().x);
                let end = f32::from(last.right()) - left + pad;
                let width: f32 = view.size.width.into();
                let (tab, tab_width) = now.current.map_or((None, 0.), |tab| {
                    (
                        Some(f32::from(tab.left()) - left + pad),
                        f32::from(tab.size.width),
                    )
                });
                // Once the list itself is drawn, after every tab in it: the tab that has the window now has said
                // where it is, not the one that had it the frame before.
                let all_said = matches!(edge, Edge::List);
                // Judged only then: part way through a frame the first tab is this frame's and the last is still the
                // one before's, which in tabs just put in another order says they run past the list when they don't.
                if all_said {
                    now.after = f32::from(last.right()) > f32::from(view.right()) + 1.;
                    now.before = scrolled > 1.;
                }
                if let (Some(tab), true) = (tab, all_said && now.seen != Some(kept.key)) {
                    let clear = 32.;
                    let from = (tab - clear).max(0.);
                    let to = (end - width).min(tab + tab_width + clear - width);
                    let mut x = scrolled;
                    if x > from {
                        x = from;
                    } else if x < to {
                        x = to;
                    }
                    now.seen = Some(kept.key);
                    if (x - scrolled).abs() > 0.01 {
                        kept.scroll.set_offset(point(px(-x), px(0.)));
                    }
                }
                if all_said && now.current.is_none() {
                    now.seen = Some(kept.key);
                }
            }
            if now != before {
                state.update(cx, |state, _| *state = now);
                window.refresh();
            }
        },
    )
    .absolute()
    .top_0();
    // The list's own, which only says the list is drawn, takes no room: what a box scrolls runs as far as any child
    // of it reaches, so one the size of the list, past its padding, would leave tabs that all fit 6px to scroll.
    match edge {
        Edge::List => probe.left(px(3.)).size_0(),
        _ => probe.left_0().size_full(),
    }
}
