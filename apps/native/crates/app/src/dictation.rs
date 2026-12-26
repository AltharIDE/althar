//! Dictation, as the app gives it to its windows: the shell's (`althar_shell::dictation`), with the speech process the
//! app carries and the models kept in the profile, as Electron's main starts it (`main.ts`).

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use althar_shell::dictation::{Dictation, DictationOptions};
use althar_shell::resources::or_built;
use althar_shell::runtime::find_node;
use althar_window::shared::dictation::set_dictation;
use gpui_kit::{App, Global};

struct Kept(Dictation);

impl Global for Kept {}

/// The tests' stand-ins, in a build with their hooks alone.
fn stands_in(name: &str) -> bool {
    cfg!(feature = "test-hooks") && std::env::var(name).is_ok_and(|on| on == "1")
}

/// Sets dictation up for the profile; no process starts until the person first dictates.
pub fn set_up(profile: &Path, cx: &mut App) {
    if cx.has_global::<Kept>() {
        return;
    }
    let fake_model = stands_in("ALTHAR_FAKE_SPEECH");
    let dictation = Dictation::new(DictationOptions {
        // The runtime runs on it, so it is there; where it isn't, the speech process says it can't start.
        node: find_node(None).unwrap_or_else(|_| "node".into()),
        script: or_built("speech/speech.js"),
        models: profile.join("speech"),
        fake_model,
        // The stand-in model hears one of its own, unless the system's is said (`ALTHAR_FAKE_MICROPHONE=0`).
        fake_microphone: match std::env::var("ALTHAR_FAKE_MICROPHONE").as_deref() {
            Ok("0") => false,
            _ => fake_model || stands_in("ALTHAR_FAKE_MICROPHONE"),
        },
        // Where there are no pages yet, none to silence.
        hush: Arc::new(|| Box::new(crate::pages::hush())),
    });
    set_dictation(Rc::new(dictation.clone()), cx);
    cx.set_global(Kept(dictation));
}

/// Stops the speech process, as the app quits.
pub fn stop(cx: &App) {
    if let Some(kept) = cx.try_global::<Kept>() {
        kept.0.stop();
    }
}
