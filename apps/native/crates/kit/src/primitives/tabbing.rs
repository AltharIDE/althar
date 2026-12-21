//! Tab and Shift-Tab inside an overlay. The app's window holds its views in gpui-base's `Root`, which binds them to its
//! own moves of focus in its key context, and a binding is heard before any part's key-down listener: an overlay that
//! keeps focus in (a modal dialog going round, a menu's Tab that stays) binds them in a key context of its own on its
//! content, which, deeper than Root's, is matched first. What it doesn't take goes on to Root (`cx.propagate()`).

use std::rc::Rc;

use gpui_kit::{App, Global, InteractiveElement, KeyBinding, Window};

/// Tab, in an overlay's content.
#[derive(Clone, PartialEq, Default, Debug, gpui_kit::Action)]
#[action(namespace = althar_overlay)]
pub struct TabNext;

/// Shift-Tab, in an overlay's content.
#[derive(Clone, PartialEq, Default, Debug, gpui_kit::Action)]
#[action(namespace = althar_overlay)]
pub struct TabBack;

/// The key context of an overlay's content.
pub const CONTEXT: &str = "AltharOverlay";

/// The bindings are made, once for the app.
struct Bound;

impl Global for Bound {}

/// Binds Tab and Shift-Tab in an overlay's content, once.
pub fn bind(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("tab", TabNext, Some(CONTEXT)),
        KeyBinding::new("shift-tab", TabBack, Some(CONTEXT)),
    ]);
}

/// What a part does with Tab: told whether it goes back (Shift-Tab).
pub type OnTab = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Hears Tab and Shift-Tab with focus in a part, before the window moves focus.
pub trait Tabbing: InteractiveElement + Sized {
    /// `on` hears Tab (`false`) and Shift-Tab (`true`); the key goes no further unless it calls `cx.propagate()`.
    fn on_tab(self, on: impl Fn(bool, &mut Window, &mut App) + 'static, cx: &mut App) -> Self {
        bind(cx);
        let on: OnTab = Rc::new(on);
        let back = on.clone();
        self.key_context(CONTEXT)
            .on_action(move |_: &TabNext, window, cx| on(false, window, cx))
            .on_action(move |_: &TabBack, window, cx| back(true, window, cx))
    }
}

impl<E: InteractiveElement> Tabbing for E {}
