//! How far the browser engine has come, for what waits on it: a page, an artifact, a file, a diagram. The app says it as
//! the engine downloads; what waits draws it in its own place, and nothing else does.

use gpui_kit::{App, Context, Global, SharedString};

/// What the engine's download is at, in words; none while nothing downloads.
#[derive(Default)]
struct EngineComing(Option<SharedString>);

impl Global for EngineComing {}

/// Says how far the engine has come, or, with none, that nothing downloads any more.
pub fn says(words: Option<SharedString>, cx: &mut App) {
    if coming(cx) != words {
        cx.set_global(EngineComing(words));
    }
}

/// How far the engine has come, for what waits on it to say.
pub fn coming(cx: &App) -> Option<SharedString> {
    cx.try_global::<EngineComing>()?.0.clone()
}

/// Has what waits on the engine drawn again as it comes, for as long as it is there.
pub fn follow<T: 'static>(cx: &mut Context<T>) {
    cx.observe_global::<EngineComing>(|_, cx| cx.notify())
        .detach();
}
