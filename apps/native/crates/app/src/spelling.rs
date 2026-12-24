//! The computer's spell checking (`althar_shell::spelling`), given to every field the window draws.

use std::{ops::Range, rc::Rc};

use althar_kit::spelling;
use althar_shell::spelling::Spelling;
use gpui_kit::{App, AsyncApp, SharedString, base::input::SpellChecker};

struct Checker(Spelling);

impl SpellChecker for Checker {
    fn misspelled_words(&self, text: &str, _: &App) -> Vec<Range<usize>> {
        self.0.misspelled(text)
    }

    /// Asked for a field's menu, which Althar's have none of, as they have none in Electron.
    fn guesses(&self, _: &str, _: &App) -> Vec<SharedString> {
        Vec::new()
    }

    /// As its guesses, from the menu there is none of.
    fn learn(&self, _: &str, _: &mut App) {}
}

/// Has the fields checked in `languages`, most preferred first; nothing is read until something is typed.
pub fn set_up(languages: Vec<String>, cx: &mut App) {
    let (spelling, found) = Spelling::of_the_computer(languages);
    spelling::set_checker(Some(Rc::new(Checker(spelling))), cx);
    cx.spawn(async move |cx: &mut AsyncApp| {
        while found.recv().await.is_ok() {
            cx.update(spelling::found_more);
        }
    })
    .detach();
}
