//! A part of a component drawn again only when what it is drawn from isn't the same: a row of a long list, a card, a
//! block of a thread. The rest of the frames it comes from the last one (GPUI's `kept`, vendor/README.md, patch
//! 82), so the pointer over one row, or a switch turned in it, costs that row.
//!
//! [`kept`] takes a key: everything the part reads that isn't a GPUI entity, compared by `PartialEq`. What reaches the part
//! from around it is compared for it ([`Around`]): the elements it stands in and beside, whose classes, attributes, states
//! and custom properties its selectors read, the text style it inherits, the theme, what is [`provided`] to it, and the
//! layer and the selection it is in. Drawn again with nothing around it drawn, it is put back in all of that.
//!
//! What the part does when pressed is made once, when it is drawn, and stays as it was while the part is kept. A handler that
//! uses what changes without the part being drawn again (the others' state, a list it adds to) reads it from a [`Latest`],
//! which its component sets anew each time it is drawn.
//!
//! [`provided`]: crate::primitives::provide::provided

use std::{any::Any, cell::RefCell, rc::Rc};

use gpui_kit::{App, BorrowAppContext as _, ElementId, Entity, Surroundings, Window};

pub use gpui_kit::kept;

use super::el::Seat;
use crate::{
    primitives::{overlay, provide},
    text::selection::{self, Selection},
    theme::Theme,
};

/// Has GPUI's kept parts, the window's own too, drawn by what the kit's elements read of what is around them.
pub(crate) fn init(cx: &mut App) {
    cx.set_surroundings(Kit);
}

struct Kit;

/// What is around a part.
struct Around {
    seat: Seat,
    /// Each held, so that none is another at the same address.
    provided: Vec<Rc<dyn Any>>,
    /// The theme, which a part can set anew for what it holds.
    theme: &'static althar_tokens::Theme,
    layers: overlay::Within,
    selected_in: Vec<Entity<Selection>>,
}

impl PartialEq for Around {
    fn eq(&self, other: &Around) -> bool {
        self.seat == other.seat
            && std::ptr::eq(self.theme, other.theme)
            && self.layers == other.layers
            && self.selected_in == other.selected_in
            && self.provided.len() == other.provided.len()
            && (self.provided.iter().zip(&other.provided))
                .all(|(one, other)| Rc::ptr_eq(one, other))
    }
}

impl Surroundings for Kit {
    fn now(&self, cx: &App) -> Rc<dyn Any> {
        Rc::new(Around {
            seat: Seat::now(),
            provided: provide::all(),
            theme: cx.global::<Theme>().tokens,
            layers: overlay::Within::now(),
            selected_in: selection::around(),
        })
    }

    fn same(&self, one: &dyn Any, other: &dyn Any) -> bool {
        let one = one.downcast_ref::<Around>();
        one.is_some() && one == other.downcast_ref::<Around>()
    }

    fn within(&self, around: &dyn Any, cx: &mut App, draw: &mut dyn FnMut(&mut App)) {
        let Some(around) = around.downcast_ref::<Around>() else {
            return draw(cx);
        };
        let theme = cx.global::<Theme>().tokens;
        let set =
            |tokens, cx: &mut App| cx.update_global(|theme: &mut Theme, _| theme.tokens = tokens);
        if !std::ptr::eq(theme, around.theme) {
            set(around.theme, cx);
        }
        around.seat.within(|| {
            provide::providing_all(around.provided.clone(), || {
                (around.layers).run(|| selection::within_all(&around.selected_in, || draw(cx)))
            })
        });
        if !std::ptr::eq(theme, around.theme) {
            set(theme, cx);
        }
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
