//! Tokens set again for what a part holds, as a CSS rule that sets a custom property does for its subtree: AskCard's
//! `--paper: var(--signal-raised)`, so what is set on it is raised in its own violet. The theme is a global the parts
//! read as they draw, so [`Retheme`] shows them a copy with those tokens changed while it lays out, prepaints and
//! paints what it holds. What opens over the window from inside it (a popover, a menu) is outside it, as a portal is
//! outside the card on the web: it takes the page's theme ([`page`]), and what it holds is laid out in it ([`outside`]).

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

use crate::theme::Theme;

/// What a part sets again: the theme it is in, and the copy it shows what it holds.
pub(crate) type Set = fn(&tokens::Theme) -> tokens::Theme;

thread_local! {
    /// The page's theme, while what is drawn is in one made from it.
    static PAGE: Cell<Option<&'static tokens::Theme>> = const { Cell::new(None) };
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

/// The page's theme, whatever a part round this sets again: what opens over the window is drawn in it.
pub(crate) fn page(cx: &App) -> &'static tokens::Theme {
    PAGE.get().unwrap_or(cx.global::<Theme>().tokens)
}

/// The page's theme, where what is drawn now is in one made from it: for a part drawn alone (`css::kept`).
pub(crate) fn around() -> Option<&'static tokens::Theme> {
    PAGE.get()
}

/// Runs `f` as in what [`around`] said.
pub(crate) fn within_page<R>(page: Option<&'static tokens::Theme>, f: impl FnOnce() -> R) -> R {
    let before = PAGE.replace(page);
    let made = f();
    PAGE.set(before);
    made
}

/// Out of every part that sets the theme again, after a panic in one ([`crate::panicked`]).
pub(crate) fn forget(cx: &mut App) {
    if let Some(page) = PAGE.take() {
        cx.global_mut::<Theme>().tokens = page;
    }
}

/// `f` in the page's theme, for what opens over the window from inside a part that sets some of it again.
pub(crate) fn outside<R>(cx: &mut App, f: impl FnOnce(&mut App) -> R) -> R {
    let Some(page) = PAGE.take() else {
        return f(cx);
    };
    let within = std::mem::replace(&mut cx.global_mut::<Theme>().tokens, page);
    let result = f(cx);
    cx.global_mut::<Theme>().tokens = within;
    PAGE.set(Some(page));
    result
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
        let page = PAGE.get();
        PAGE.set(page.or(Some(before.tokens)));
        let result = f(cx);
        PAGE.set(page);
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

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::theme::Appearance;

    /// A part's own theme is what it holds alone: what opens from inside it is in the page's, and it is back after.
    #[test]
    fn what_opens_from_inside_is_in_the_pages_theme() {
        let cx = TestAppContext::single();
        cx.update(|cx| {
            Theme::set(Appearance::Dark, cx);
            let base = cx.global::<Theme>().tokens;
            let raised: Set = |theme| tokens::Theme {
                paper: theme.signal_raised,
                ..*theme
            };
            let paper = |cx: &App| cx.global::<Theme>().tokens.paper;
            Retheme::within(raised, cx, |cx| {
                assert_eq!(paper(cx), base.signal_raised);
                Retheme::within(raised, cx, |cx| assert_eq!(page(cx).paper, base.paper));
                assert_eq!(outside(cx, |cx| paper(cx)), base.paper);
                assert_eq!(paper(cx), base.signal_raised);
                assert_eq!(page(cx).paper, base.paper);
            });
            assert_eq!(paper(cx), base.paper);
        });
    }
}
