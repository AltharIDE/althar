//! `primitives/VisuallyHidden`: text for screen readers only.

use crate::{
    css,
    observe::{self, DomSaid, Says},
};
use gpui_kit::{
    App, IntoElement, ParentElement, RenderOnce, SharedString, StyleRefinement, Styled, Window,
    div, px,
};

/// Text for screen readers only, hidden as Radix's `VisuallyHidden` hides it: in a 1px box pulled out of the flow, and
/// clipped away entirely (`clip: rect(0 0 0 0)`), so nothing of it is painted and it takes no room.
///
/// GPUI names a part by its `aria_label`, not by the text it holds, so a part that the web names through words hidden
/// here (a status, a button whose glyph says it) names itself with the same words: this keeps them in the part, where
/// the web has them, and out of sight.
#[derive(IntoElement)]
pub struct VisuallyHidden {
    text: SharedString,
    style: StyleRefinement,
}

impl Styled for VisuallyHidden {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl VisuallyHidden {
    pub fn new(text: impl Into<SharedString>) -> VisuallyHidden {
        VisuallyHidden {
            text: text.into(),
            style: StyleRefinement::default(),
        }
    }

    /// The words it holds.
    pub fn text(&self) -> &SharedString {
        &self.text
    }
}

impl RenderOnce for VisuallyHidden {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // `position: absolute; width: 1px; height: 1px; margin: -1px; overflow: hidden; white-space: nowrap`, and the
        // clip to nothing as a box of no size that clips what it holds.
        let mut hidden = div();
        *hidden.style() = self.style;
        let hidden = hidden
            .absolute()
            .size(px(1.))
            .m(px(-1.))
            .overflow_hidden()
            .whitespace_nowrap()
            .child(
                div().size(px(0.)).overflow_hidden().flex().child(
                    // Its words are whole, whatever cuts the words around it: `text-overflow` isn't inherited on
                    // the web, and GPUI's is, from a name cut with "…" these are hidden in. Set in an item as wide
                    // as they are, they overflow nothing.
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(self.text.clone()),
                ),
            )
            .into_any_element();
        // The web's `<span>` where the page is read: its words with the space that sets them apart from those before, which
        // isn't painted at a line's start.
        match observe::READS {
            true => observe::dom_element(
                hidden,
                DomSaid {
                    tag: "span".into(),
                    says: vec![Says::Words(self.text.clone())],
                    text: self.text,
                    within: css::el::within(),
                    computed: [("position", "absolute"), ("overflow", "hidden")]
                        .map(|(name, value)| (name.into(), value.into()))
                        .into(),
                    ..DomSaid::default()
                },
            ),
            false => hidden,
        }
    }
}
