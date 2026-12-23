//! Focus moved quietly (`focusQuietly.ts`): without scrolling every scroller around it to reveal it, as a browser's
//! `focus()` does; the part's own scroller shows it if need be, and nothing beyond it. GPUI's focus scrolls nothing
//! of itself, so [`focus_quietly`] is focus and [`reveal_in_scroller`] on the part's own scroller.

use gpui_kit::{App, Bounds, FocusHandle, Pixels, ScrollHandle, Window, point, px};

/// The scroller a page's parts are in, given to them ([`crate::primitives::Provide`]) by the screen that scrolls, so
/// that one which grows can bring itself into view.
pub struct Scroller(pub ScrollHandle);

/// Where a part brought into view stands in its scroller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Block {
    /// At the nearest edge, where it is out of view.
    #[default]
    Nearest,
    /// In its middle, where it is out of view; one taller than the scroller from its top.
    Center,
}

/// How far down to scroll a scroller drawn at `scroller` to bring `item` (drawn at `item`) into view, from its
/// scroll now: 0 where it shows already (`revealInScroller`, as px to add to `scrollTop`).
pub fn reveal_by(item: Bounds<Pixels>, scroller: Bounds<Pixels>, block: Block) -> f32 {
    let (top, bottom, height) = (
        f32::from(item.top()),
        f32::from(item.bottom()),
        f32::from(item.size.height),
    );
    let (box_top, box_bottom, box_height) = (
        f32::from(scroller.top()),
        f32::from(scroller.bottom()),
        f32::from(scroller.size.height),
    );
    match block {
        Block::Center if top >= box_top && bottom <= box_bottom => 0.,
        // A target taller than the scroller is shown from its top, not its middle.
        Block::Center if height > box_height => top - box_top,
        Block::Center => top + height / 2. - (box_top + box_height / 2.),
        Block::Nearest if top < box_top => -(box_top - top),
        Block::Nearest if bottom > box_bottom => (bottom - box_bottom).min(top - box_top),
        Block::Nearest => 0.,
    }
}

/// Brings `item` into view only inside its own scroller, and only when it is out of view there.
pub fn reveal_in_scroller(scroll: &ScrollHandle, item: Bounds<Pixels>, block: Block) {
    let by = reveal_by(item, scroll.bounds(), block);
    if by == 0. {
        return;
    }
    let offset = scroll.offset();
    // GPUI's offset grows negative as it scrolls down, and stops at its end.
    let y = (offset.y - px(by)).clamp(-scroll.max_offset().y, px(0.));
    scroll.set_offset(point(offset.x, y));
}

/// Moves focus to `handle`, revealing `item` in its own scroller where it is given.
pub fn focus_quietly(
    handle: &FocusHandle,
    reveal: Option<(&ScrollHandle, Bounds<Pixels>)>,
    window: &mut Window,
    cx: &mut App,
) {
    window.focus(handle, cx);
    if let Some((scroll, item)) = reveal {
        reveal_in_scroller(scroll, item, Block::Nearest);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::size;

    use super::*;

    /// A 400px scroller at the top of the page, and a target in it.
    fn at(top: f32, height: f32) -> (Bounds<Pixels>, Bounds<Pixels>) {
        (
            Bounds::new(point(px(0.), px(top)), size(px(100.), px(height))),
            Bounds::new(point(px(0.), px(0.)), size(px(100.), px(400.))),
        )
    }

    #[test]
    fn leaves_a_target_that_is_in_view_where_it_is() {
        let (item, scroller) = at(100., 100.);
        assert_eq!(reveal_by(item, scroller, Block::Center), 0.);
        assert_eq!(reveal_by(item, scroller, Block::Nearest), 0.);
    }

    #[test]
    fn scrolls_only_the_scroller_to_the_nearest_edge() {
        let (item, scroller) = at(350., 150.);
        assert_eq!(reveal_by(item, scroller, Block::Nearest), 100.);
        let (item, scroller) = at(-30., 20.);
        assert_eq!(reveal_by(item, scroller, Block::Nearest), -30.);
    }

    #[test]
    fn centers_a_target_that_is_out_of_view_and_starts_a_taller_one_at_its_top() {
        let (item, scroller) = at(600., 100.);
        assert_eq!(reveal_by(item, scroller, Block::Center), 450.);
        let (item, scroller) = at(50., 1000.);
        assert_eq!(reveal_by(item, scroller, Block::Center), 50.);
    }
}
