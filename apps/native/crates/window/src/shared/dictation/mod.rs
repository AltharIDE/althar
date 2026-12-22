//! Dictation as the app gives it (`shared/dictation`; ADR-017): the port the window's composers and its settings reach
//! the microphone and the speech process by (`althar_client::dictation::Dictates`). Where none is given, as in a test,
//! a window shows no microphone.
//!
//! A composer dictates by two calls ([`view`]): its pane keeps a [`Voice`] made with [`voice_of`], and draws its composer
//! through [`view::dictating`], which puts the microphone, the tray, what another thread carries and the keys on it.
//! The window draws the rest once ([`view::DictationOver`]): what is carried where no composer shows, and dictation said
//! from anywhere.

pub mod live;
pub mod microphones;
pub mod sessions;
pub mod text;
pub mod view;
pub mod vocabulary;
pub mod voice;

use std::rc::Rc;

use althar_client::dictation::Dictates;
use gpui_kit::{App, Global};

pub use sessions::{Destination, Dictations};
pub use voice::Voice;

use crate::model::Scope;
use crate::state::Saved;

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

/// The dictation of the composer of the draft at `key`, telling `scope` as what it shows changes; none where the window
/// can't dictate.
pub fn voice_of(saved: &Saved, key: &str, scope: &Scope, cx: &App) -> Option<Voice> {
    let host = dictation(cx)?;
    Some(Voice::new(&Dictations::of(saved, scope), host, key, scope))
}
