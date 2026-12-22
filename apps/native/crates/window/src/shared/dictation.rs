//! Dictation as the app gives it (`shared/dictation`; ADR-017): the port the window's composers and its settings reach
//! the microphone and the speech process by (`althar_client::dictation::Dictates`). Where none is given, as in a test,
//! a window shows no microphone. What writes down as the person speaks (`live.ts`), each thread's dictation
//! (`sessions.ts`) and what draws it are not ported yet.

use std::rc::Rc;

use althar_client::dictation::Dictates;
use gpui_kit::{App, Global};

struct Host(Rc<dyn Dictates>);

impl Global for Host {}

/// Gives the window dictation, once as the app starts.
pub fn set_dictation(host: Rc<dyn Dictates>, cx: &mut App) {
    cx.set_global(Host(host));
}

/// This computer's dictation, where the app gives it.
pub fn dictation(cx: &App) -> Option<Rc<dyn Dictates>> {
    cx.try_global::<Host>().map(|host| host.0.clone())
}
