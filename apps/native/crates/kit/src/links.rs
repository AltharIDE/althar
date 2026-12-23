//! A link's press, wherever a part of the kit draws one: the page it opens, as the web's `window.open` and `<a>` ask the
//! window for it. The app says once what opens them ([`opened_by`]), so that what a window may open is decided in one
//! place; with nothing said, the system opens them.

use std::rc::Rc;

use gpui_kit::{App, Global};

type Opens = Rc<dyn Fn(&str, &mut App)>;

struct OpenedBy(Opens);

impl Global for OpenedBy {}

struct OutsideBy(Opens);

impl Global for OutsideBy {}

/// Has `opens` open every link pressed from now on.
pub fn opened_by(opens: impl Fn(&str, &mut App) + 'static, cx: &mut App) {
    cx.set_global(OpenedBy(Rc::new(opens)));
}

/// Opens the page at `address`, as a press on a link to it does.
pub fn open(address: &str, cx: &mut App) {
    match cx.try_global::<OpenedBy>().map(|by| by.0.clone()) {
        Some(opens) => opens(address, cx),
        None => cx.open_url(address),
    }
}

struct OutsideBy(Opens);

impl Global for OutsideBy {}

/// Has `opens` open what goes to the person's own browser from now on ([`outside`]).
pub fn outside_by(opens: impl Fn(&str, &mut App) + 'static, cx: &mut App) {
    cx.set_global(OutsideBy(Rc::new(opens)));
}

/// Opens `address` in the person's own browser, never in a page of Althar's: a sign-in, or a page's Open in your browser.
pub fn outside(address: &str, cx: &mut App) {
    match cx.try_global::<OutsideBy>().map(|by| by.0.clone()) {
        Some(opens) => opens(address, cx),
        None => cx.open_url(address),
    }
}
