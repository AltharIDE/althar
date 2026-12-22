//! A part of a component drawn again only when what it is drawn from isn't the same: a row of a long list, a card, a
//! block of a thread. The rest of the frames it comes from the last one (GPUI's `kept`, vendor/README.md, patch 80), so
//! the pointer over one row, or a switch turned in it, costs that row.
//!
//! [`kept`] takes a key: everything the part reads that isn't a GPUI entity, compared by `PartialEq`. What reaches the part
//! from around it is compared for it: the elements it stands in and beside, whose classes, attributes, states and custom
//! properties its selectors read, the text style it inherits, the theme, and what is [`provided`] to it.
//!
//! What the part does when pressed is made once, when it is drawn, and stays as it was while the part is kept. A handler that
//! uses what changes without the part being drawn again (the others' state, a list it adds to) reads it from a [`Latest`],
//! which its component sets anew each time it is drawn.
//!
//! [`provided`]: crate::primitives::provide::provided

use std::{any::Any, cell::RefCell, rc::Rc};

use gpui_kit::{App, ElementId, IntoElement, RenderOnce, Window};

use super::el::{Seat, seat};
use crate::{primitives::provide, theme::ActiveTheme as _};

/// The element `draw` makes, drawn again only as `key`, or what is around it, isn't what it was, or an entity it read is
/// notified. `id` is its own among what is beside it.
///
/// It stands where it is put: its first [`super::El`] in the place of the foreign element it is
/// ([`super::El::element`]).
pub fn kept<K, E>(
    id: impl Into<ElementId>,
    key: K,
    draw: impl FnOnce(&mut Window, &mut App) -> E + 'static,
) -> impl IntoElement
where
    K: PartialEq + 'static,
    E: IntoElement,
{
    Part {
        id: id.into(),
        key,
        draw: Box::new(|window, cx| draw(window, cx).into_any_element()),
    }
}

type Draw = Box<dyn FnOnce(&mut Window, &mut App) -> gpui_kit::AnyElement>;

#[derive(IntoElement)]
struct Part<K: PartialEq + 'static> {
    id: ElementId,
    key: K,
    draw: Draw,
}

/// What is around a part.
struct Around {
    seat: Seat,
    /// Each held, so that none is another at the same address.
    provided: Vec<Rc<dyn Any>>,
    /// The theme, which a part can set anew for what it holds.
    theme: &'static althar_tokens::Theme,
}

impl PartialEq for Around {
    fn eq(&self, other: &Around) -> bool {
        self.seat == other.seat
            && std::ptr::eq(self.theme, other.theme)
            && self.provided.len() == other.provided.len()
            && (self.provided.iter().zip(&other.provided))
                .all(|(one, other)| Rc::ptr_eq(one, other))
    }
}

impl<K: PartialEq + 'static> RenderOnce for Part<K> {
    // As it is laid out, what is around it is in reach.
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let around = Around {
            seat: seat(),
            provided: provide::all(),
            theme: cx.theme().tokens,
        };
        gpui_kit::kept(self.id, (self.key, around), self.draw)
    }
}

/// What a component last had of something, for the handlers of its kept parts: they were made when their part was drawn, and
/// read it when they are pressed.
pub struct Latest<T>(Rc<RefCell<T>>);

impl<T> Clone for Latest<T> {
    fn clone(&self) -> Self {
        Latest(self.0.clone())
    }
}

impl<T: Clone + 'static> Latest<T> {
    /// `now`, kept under `id` from one drawing of the component to the next.
    pub fn of(id: impl Into<ElementId>, now: T, window: &mut Window, cx: &mut App) -> Latest<T> {
        let first = now.clone();
        let kept = window.use_keyed_state(id, cx, move |_, _| Latest(Rc::new(RefCell::new(first))));
        let latest = kept.read(cx).clone();
        *latest.0.borrow_mut() = now;
        latest
    }

    pub fn get(&self) -> T {
        self.0.borrow().clone()
    }
}
