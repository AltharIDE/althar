//! `SettingNote`: one line about how a section stands, on a panel of its own; violet, with a dot, only where it is
//! the person's to act on.

use althar_kit::css::el;
use gpui_kit::{AnyElement, App, IntoElement, RenderOnce, Window, prelude::FluentBuilder as _};
use serde::Deserialize;

use super::PARTS;
use crate::said::Said;

/// How the line stands: plainly, or waiting on the person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingNoteTone {
    #[default]
    Plain,
    Yours,
}

/// A line that says how something stands, or waits on the person.
#[derive(IntoElement)]
pub struct SettingNote {
    tone: SettingNoteTone,
    words: Said,
    action: Option<AnyElement>,
}

impl SettingNote {
    pub fn new(words: impl Into<Said>) -> SettingNote {
        SettingNote {
            tone: SettingNoteTone::Plain,
            words: words.into(),
            action: None,
        }
    }

    pub fn tone(mut self, tone: SettingNoteTone) -> SettingNote {
        self.tone = tone;
        self
    }

    /// What the person can do about it, at its end.
    pub fn action(mut self, action: impl IntoElement) -> SettingNote {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for SettingNote {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let yours = self.tone == SettingNoteTone::Yours;
        el(&PARTS, "note")
            .attr("data-tone", if yours { "yours" } else { "plain" })
            .when(yours, |note| {
                note.child(
                    el(&PARTS, "noteDot")
                        .tag("span")
                        .attr("aria-hidden", "true"),
                )
            })
            .child(self.words.into(el(&PARTS, "noteWords").tag("span")))
            .when_some(self.action, |note, action| note.element(action))
    }
}
