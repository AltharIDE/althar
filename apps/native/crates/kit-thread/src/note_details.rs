//! `thread/NoteDetails`: what a line of the thread is built on, kept under it: a host's raw answer, or failed
//! checks' logs. Folded until asked for; open, raw text is wrapped at the column and scrolls up and down inside a
//! limit, never sideways. `drawn` content, such as `FailedLogs`, lays itself out.
//!
//! The trigger's caret turns as the fold opens; the engine draws no turn, so it is the `Caret`'s own picture, as
//! everywhere. The web's tests of it are the line's (`AltharLine` with `details`): they are DOM tests, and there is
//! no logic in it to hold apart from them.

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    observe::Observe as _,
    primitives::{Caret, Disclosure, DisclosureTrigger, Fold, OpenWith, Pressable},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Styled as _, Window, div,
};

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/NoteDetails/NoteDetails.module.css");

/// What it folds.
#[allow(
    clippy::large_enum_variant,
    reason = "one is held while it is made, then used"
)]
enum Content {
    /// Raw text, in a block of its own.
    Raw(SharedString),
    /// A part that lays itself out.
    Drawn(El),
}

/// What a line is built on, folded under it.
#[derive(IntoElement)]
pub struct NoteDetails {
    id: ElementId,
    content: Content,
    label: Option<SharedString>,
}

impl NoteDetails {
    /// A host's raw answer, as text.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> NoteDetails {
        NoteDetails {
            id: id.into(),
            content: Content::Raw(text.into()),
            label: None,
        }
    }

    /// Something that lays itself out, such as failed checks' logs: only the gap under the trigger is its own.
    pub fn drawn(id: impl Into<ElementId>, drawn: El) -> NoteDetails {
        NoteDetails {
            id: id.into(),
            content: Content::Drawn(drawn),
            label: None,
        }
    }

    /// What the trigger says, where not Details.
    pub fn label(mut self, label: impl Into<SharedString>) -> NoteDetails {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for NoteDetails {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for NoteDetails {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let id = self.id;
        let label: SharedString = self
            .label
            .unwrap_or_else(|| words().kit.thread.note_details.label.into());
        let body = match self.content {
            Content::Raw(text) => el(&STYLES, "body").tag("pre").text(text),
            Content::Drawn(drawn) => el(&STYLES, "drawn").child(drawn),
        };
        let row_id: ElementId = (id.clone(), "trigger").into();
        el(&STYLES, "details")
            .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                (
                    lazy(move |window, cx| {
                        let forced = forced::take(Kind::new("button"));
                        let mut pressable = Pressable::new(row_id.clone(), label.clone(), forced);
                        pressable.focus = Some(opening.focus);
                        pressable.expanded = opening.expanded;
                        let (root, pointer) = pressable.build(window, cx);
                        el(&STYLES, "trigger")
                            .tag("button")
                            .id(row_id)
                            .pointer(pointer)
                            .on(root)
                            // A button is as wide as what it holds, where a block would fill its line.
                            .finish(|row| div().flex().child(row.observe()).into_any_element())
                            .text(label)
                            .element(Caret::new().open(opening.expanded.unwrap_or(false)))
                    })
                    .into_any_element(),
                    true,
                )
            }))))
            .element(Fold::new().bleed(false).child(body))
            .on(div().id((id.clone(), "details")))
            .finish(move |host| Disclosure::new(id).child(host).into_any_element())
    }
}

#[cfg(test)]
mod window_tests {
    //! The web's `NoteDetails.test.tsx`, three cases: two ("says its line, with the raw answer folded until Details
    //! is opened" and "has no Details where it has no answer") are in `althar_line.rs`'s `window_tests`, which draws
    //! the line they are of. The third, the block that wraps, is here. The tag (`PRE`) and class (`body`) it reads
    //! are the DOM's own: what is drawn is read instead.

    use gpui_kit::{IntoElement as _, ParentElement as _, Role, Styled as _, div, px};

    use super::NoteDetails;
    use crate::{
        flow_test::{app, open, press, says, texts},
        part::IntoEl as _,
    };

    #[test]
    fn it_keeps_the_answer_pretty_printed_in_a_block_that_wraps_rather_than_scrolls_sideways() {
        let long = "x".repeat(200);
        let raw = format!("{{\n  \"status\": 200,\n  \"url\": \"https://github.com/{long}\"\n}}");
        let mut app = app();
        let cx = open(&mut app, move |window, cx| {
            div()
                .w(px(320.))
                .child(NoteDetails::new("details", raw.clone()).into_el(window, cx))
                .into_any_element()
        });
        press(Role::Button, "Details", cx);
        // Pretty-printed: its lines stay as they were broken.
        assert!(says("\"status\": 200", cx));
        // Wrapped at the column: the long line is more than one, and none holds it whole.
        let lines = texts(cx);
        let wrapped: Vec<&String> = lines.iter().filter(|line| line.contains("xxxx")).collect();
        assert!(wrapped.len() > 1, "the long line wraps: {wrapped:?}");
        assert!(wrapped.iter().all(|line| !line.contains(&long)));
        let seen: usize = wrapped
            .iter()
            .map(|line| line.matches('x').count())
            .sum();
        assert_eq!(seen, 200, "nothing of it is lost");
    }
}
