//! Substitutions and Speech of a Mac's Edit menu: what is typed in Althar's fields is substituted by AppKit
//! (`althar_shell::words`), and what is selected in the window in front read aloud.

use std::{future::Future, pin::Pin, rc::Rc};

use althar_kit::editing::{self, Substituted, Substitutes};
use althar_shell::words::{self, Kind};
use gpui_kit::App;

use crate::menus::{
    MenuDoes, ShowSubstitutions, SmartDashes, SmartQuotes, StartSpeaking, StopSpeaking,
    TextReplacement,
};

struct AppKit;

impl Substitutes for AppKit {
    fn on(&self) -> bool {
        words::substitutes()
    }

    fn asked(&self, typed: &str) -> Pin<Box<dyn Future<Output = Substituted>>> {
        let answer = words::substituted(typed);
        Box::pin(async move { answer.recv().await.ok().flatten() })
    }
}

/// Has the fields substituted, and the menu's items handled.
pub fn install(does: Rc<dyn MenuDoes>, cx: &mut App) {
    editing::set_substitutes(Rc::new(AppKit), cx);
    cx.on_action(|_: &ShowSubstitutions, _| words::show_substitutions());
    cx.on_action(|_: &SmartQuotes, _| Kind::Quotes.turn());
    cx.on_action(|_: &SmartDashes, _| Kind::Dashes.turn());
    cx.on_action(|_: &TextReplacement, _| Kind::Replacements.turn());
    cx.on_action(|_: &StopSpeaking, _| words::stop_speaking());
    cx.on_action(move |_: &StartSpeaking, cx| {
        let does = does.clone();
        // Once the press is over: from a window's own update that window can't be reached.
        cx.defer(move |cx| {
            let Some(window) = does.in_front(cx) else {
                return;
            };
            let said = window.update(cx, |_, window, cx| editing::to_speak(window, cx));
            if let Ok(Some(said)) = said {
                words::speak(&said);
            }
        });
    });
}
