//! `SettingInfo`: what a page, a section or a setting says beyond its name, behind an ⓘ beside it, on hover or focus.

use althar_kit::{
    css::el,
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{Align, HoverCard, Opener, Opening, Placement, Pressable},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, IntoElement, RenderOnce, SharedString, Window,
    prelude::FluentBuilder as _,
};

use super::PARTS;
use crate::said::Said;

/// The card's width: its `<HoverCard width={300}>`, held to `.card`'s `max-width` of 280, as the web's is.
const CARD: f32 = 280.;

/// An ⓘ beside a name, which says the rest: a page never has a lede and a section never a line under its name; a row
/// has at most one short line under it, and the rest goes here.
#[derive(IntoElement)]
pub struct SettingInfo {
    id: ElementId,
    card: Said,
    /// The card's words, which describe the ⓘ: the card's own where it is words.
    words: Option<SharedString>,
    label: Option<SharedString>,
}

impl SettingInfo {
    pub fn new(id: impl Into<ElementId>, card: impl Into<Said>) -> SettingInfo {
        SettingInfo {
            id: id.into(),
            card: card.into(),
            words: None,
            label: None,
        }
    }

    /// Its name, in place of the kit's (`words.kit.setup.settingInfo.label`): what it is about.
    pub fn label(mut self, label: impl Into<SharedString>) -> SettingInfo {
        self.label = Some(label.into());
        self
    }

    /// What its card says, where the card isn't words: read as the ⓘ's description.
    pub fn words(mut self, words: impl Into<SharedString>) -> SettingInfo {
        self.words = Some(words.into());
        self
    }
}

impl RenderOnce for SettingInfo {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let label = self
            .label
            .unwrap_or_else(|| words().kit.setup.setting_info.label.into());
        let said = self
            .words
            .or_else(|| self.card.words().cloned())
            .unwrap_or_default();
        let shown = window.use_keyed_state((self.id.clone(), "shown"), cx, |_, _| false);
        let open = *shown.read(cx);
        let card = match self.card {
            Said::Words(words) => words.into_any_element(),
            Said::Element(element) => element,
            line @ Said::Line(_) => line.into(althar_kit::css::El::new()).into_any_element(),
        };
        HoverCard::new(
            self.id.clone(),
            Info {
                id: (self.id, "info").into(),
                label,
                open,
                forced: forced::take(Kind::new("button")),
                focus: None,
                description: None,
            },
            card,
            said,
        )
        .placement(Placement::Above)
        .align(Align::Start)
        .width(CARD)
        .on_open_change(move |open, _, cx| {
            shown.update(cx, |shown, cx| {
                *shown = open;
                cx.notify();
            });
        })
    }
}

/// The ⓘ itself, a round button the card describes.
#[derive(IntoElement)]
struct Info {
    id: ElementId,
    label: SharedString,
    /// Its card shows: in ink, as `[data-state$='open']` has it.
    open: bool,
    forced: Forced,
    focus: Option<FocusHandle>,
    description: Option<SharedString>,
}

impl althar_kit::primitives::Presses for Info {}

impl Opener for Info {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.focus = Some(opening.focus);
        self.description = opening.description;
        (self.into_any_element(), true)
    }
}

impl RenderOnce for Info {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: self.focus,
            description: self.description,
            ..Pressable::new(self.id.clone(), self.label, self.forced)
        }
        .build(window, cx);
        el(&PARTS, "info")
            .tag("button")
            .when(self.open, |info| info.attr("data-state", "instant-open"))
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|info| info.observe().into_any_element())
            .glyph(Icon::new(IconName::Info).size(13.))
    }
}

/// A note cut for a row ([`cut_note`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutNote {
    /// The line under the name.
    pub line: Option<SharedString>,
    /// The rest, for the ⓘ.
    pub more: Option<SharedString>,
}

/// A note cut for a row: its first sentence, where that is short (80 characters at most, as the web's default), as
/// the line under the name, and the rest for the ⓘ; a long first sentence goes whole under the ⓘ.
pub fn cut_note(note: &str) -> CutNote {
    cut_note_at(note, 80)
}

/// [`cut_note`], with what counts as short.
pub fn cut_note_at(note: &str, short: usize) -> CutNote {
    // `/^(.+?[.!?])\s+(\S.*)$/su`: the shortest head that ends a sentence, then space, then the rest, which starts
    // with something that isn't space.
    let mut found = None;
    for (seen, (at, ch)) in note.char_indices().enumerate() {
        if seen < 1 || !matches!(ch, '.' | '!' | '?') {
            continue;
        }
        let after = at + ch.len_utf8();
        let rest = note[after..].trim_start();
        if rest.len() < note.len() - after && !rest.is_empty() {
            found = Some((&note[..after], rest));
            break;
        }
    }
    let (first, rest) = match found {
        Some((first, rest)) => (first, Some(rest)),
        None => (note, None),
    };
    // JavaScript's `length` counts UTF-16 units.
    if first.encode_utf16().count() > short {
        return CutNote {
            line: None,
            more: Some(note.to_owned().into()),
        };
    }
    CutNote {
        line: Some(first.to_owned().into()),
        more: rest.map(|rest| rest.to_owned().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{cut_note, cut_note_at};

    #[test]
    fn a_short_first_sentence_is_the_line_and_the_rest_goes_under_the_info() {
        let cut = cut_note("As a task starts from one. It moves back when the task is discarded.");
        assert_eq!(cut.line.as_deref(), Some("As a task starts from one."));
        assert_eq!(
            cut.more.as_deref(),
            Some("It moves back when the task is discarded.")
        );
    }

    #[test]
    fn one_sentence_is_the_line_alone() {
        let cut = cut_note("As a task starts from one.");
        assert_eq!(cut.line.as_deref(), Some("As a task starts from one."));
        assert_eq!(cut.more, None);
    }

    #[test]
    fn a_long_first_sentence_goes_whole_under_the_info() {
        let note = "The lead brings main in, fixes the clashing lines and runs the checks again. Then it pushes.";
        let cut = cut_note_at(note, 40);
        assert_eq!(cut.line, None);
        assert_eq!(cut.more.as_deref(), Some(note));
    }

    #[test]
    fn a_full_stop_inside_a_word_doesnt_end_the_sentence() {
        let cut = cut_note("Runs v2.1 of it. Then stops.");
        assert_eq!(cut.line.as_deref(), Some("Runs v2.1 of it."));
        assert_eq!(cut.more.as_deref(), Some("Then stops."));
    }
}
