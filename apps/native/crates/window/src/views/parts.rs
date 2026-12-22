//! Parts of a view drawn again only as what they are drawn from changes, so a frame costs what changed in it: the
//! pointer over a row, a letter typed or a switch turning draws the part it is in, and the rest of the window comes
//! from the last frame (GPUI's `kept`, vendor/README.md, patch 80).
//!
//! What a part is drawn from, and how a change of it is known:
//!
//! - **Its view**, and any other entity it reads: by `notify`, seen by itself.
//! - **The view models** ([`crate::model`]), which are shared by `Rc`: by [`moved`], which every one of them moves as it
//!   says it changed. So a part is drawn again as any model says it did, whichever it reads.
//! - **The kit's theme, the words' language, the text's size, motion**: by the whole window, which is drawn again whole.
//! - **Anything else** has to be in its key, or to notify the view.
//!
//! What moves by itself in a part (a transition, a caret, a spinner drawn by its view) notifies the part it is in and no
//! other. What asks for the next frame straight from a view's `render`, outside any part, draws every part of it again.

use gpui_kit::{Context, ElementId, Entity, IntoElement, Kept, Render, Window, kept};

use crate::model::moved;

/// A part of the view `cx` is of, drawn by `draw`: again only as the view is notified, or a model says it changed.
///
/// `draw` runs once the view's `render` is over. What `render` works out and `draw` uses is as it was when the part was
/// last drawn: what isn't the view's, a model's or an entity's goes in [`part_by`]'s key.
pub fn part<V: 'static, E: IntoElement>(
    id: impl Into<ElementId>,
    cx: &Context<V>,
    draw: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> E + 'static,
) -> Kept<(u64, ())> {
    part_by(id, (), cx, draw)
}

/// [`part`], and drawn again as `key` isn't what it was.
pub fn part_by<V: 'static, K: PartialEq + 'static, E: IntoElement>(
    id: impl Into<ElementId>,
    key: K,
    cx: &Context<V>,
    draw: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> E + 'static,
) -> Kept<(u64, K)> {
    let view = cx.entity();
    kept(id, (moved(), key), move |window, cx| {
        view.update(cx, |view, cx| draw(view, window, cx).into_any_element())
    })
}

/// A view in another, drawn again only as it is notified, or a model says it changed.
pub fn view<V: Render>(view: &Entity<V>) -> Kept<u64> {
    view.clone().kept_by(moved())
}
