//! Tokens set again for what a part holds, as a CSS rule that sets a custom property does for its subtree: AskCard's
//! `--paper: var(--signal-raised)`, so what is set on it is raised in its own violet. The theme is a global the parts
//! read as they draw, so [`Retheme`] shows them a copy with those tokens changed while it lays out, prepaints and
//! paints what it holds. What opens over the window from inside it (a popover, a menu) is drawn after, outside it, as
//! a portal is outside the card on the web.

use std::{cell::RefCell, collections::HashMap};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

use crate::theme::Theme;

/// What a part sets again: the theme it is in, and the copy it shows what it holds.
pub(crate) type Set = fn(&tokens::Theme) -> tokens::Theme;

thread_local! {
    /// Each copy made, by the theme it was made from and what made it, kept for the app's life: a handful at most.
    static COPIES: RefCell<HashMap<(usize, usize), &'static tokens::Theme>> = RefCell::new(HashMap::new());
}

fn copy(base: &'static tokens::Theme, set: Set) -> &'static tokens::Theme {
    let key = (base as *const tokens::Theme as usize, set as usize);
    COPIES.with(|copies| {
        *copies
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| Box::leak(Box::new(set(base))))
    })
}

/// `child`, drawn in the theme `set` makes of the one around it.
pub(crate) struct Retheme {
    set: Set,
    child: AnyElement,
}

impl Retheme {
    pub fn new(set: Set, child: impl IntoElement) -> Retheme {
        Retheme {
            set,
            child: child.into_any_element(),
        }
    }

    fn within<R>(set: Set, cx: &mut App, f: impl FnOnce(&mut App) -> R) -> R {
        let before = *cx.global::<Theme>();
        cx.global_mut::<Theme>().tokens = copy(before.tokens, set);
        let result = f(cx);
        cx.global_mut::<Theme>().tokens = before.tokens;
        result
    }
}

impl Element for Retheme {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = &mut self.child;
        (
            Retheme::within(self.set, cx, |cx| child.request_layout(window, cx)),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        Retheme::within(self.set, cx, |cx| child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        Retheme::within(self.set, cx, |cx| child.paint(window, cx));
    }
}
