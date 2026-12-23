//! Tab and Shift-Tab inside an overlay. The app's window holds its views in gpui-base's `Root`, which binds them to its
//! own moves of focus in its key context, and a binding is heard before any part's key-down listener: an overlay that
//! keeps focus in (a modal dialog going round, a menu's Tab that stays) binds them in a key context of its own on its
//! content, which, deeper than Root's, is matched first. What it doesn't take goes on to Root (`cx.propagate()`).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{App, Global, InteractiveElement, KeyBinding, Subscription, Unbind, Window};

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

thread_local! {
    /// Whether the keys were moved by Tab for the frame to come.
    static TABBED: Cell<bool> = const { Cell::new(false) };
}

/// The app's Tab is listened for, once, before anything takes it.
struct Heard(#[expect(dead_code, reason = "kept for as long as the app is")] Subscription);

impl Global for Heard {}

/// Hears Tab wherever the focus is, or was: kept in a modal dialog where what had it is gone, and known to what it lands
/// on ([`tabbed`]).
pub(super) fn hear(cx: &mut App) {
    if cx.has_global::<Heard>() {
        return;
    }
    let heard = cx.intercept_keystrokes(|event, window, cx| {
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key != "tab" || modifiers.control || modifiers.alt || modifiers.platform
        {
            return;
        }
        TABBED.set(true);
        // Through the frame that draws where it landed.
        window.on_next_frame(|window, _| window.on_next_frame(|_, _| TABBED.set(false)));
        if super::overlay::keep_tab(modifiers.shift, window, cx) {
            cx.stop_propagation();
        }
    });
    cx.set_global(Heard(heard));
}

/// Whether what has just taken the focus was given it by Tab.
pub(super) fn tabbed() -> bool {
    TABBED.get()
}

/// The key context of a field of several lines.
pub(super) const AREA: &str = "AltharArea";

struct AreaBound;

impl Global for AreaBound {}

/// Tab and Shift-Tab in a field of several lines move on, as in a web page's: GPUI's own indents a line with them.
/// Taken off the input alone, so an overlay it stands in, and the window, hear the key as from any field.
pub(super) fn leave_areas(cx: &mut App) {
    if cx.has_global::<AreaBound>() {
        return;
    }
    cx.set_global(AreaBound);
    let within = format!("{AREA} > Input");
    cx.bind_keys([
        KeyBinding::new("tab", Unbind("input::IndentInline".into()), Some(&within)),
        KeyBinding::new(
            "shift-tab",
            Unbind("input::OutdentInline".into()),
            Some(&within),
        ),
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
