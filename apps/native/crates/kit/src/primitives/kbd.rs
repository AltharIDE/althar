//! `primitives/Kbd`: a key or shortcut, as a keycap.

use althar_tokens as tokens;
use gpui_kit::{
    App, IntoElement, ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled,
    Window, div, px,
};

use crate::{
    fonts::Family,
    text::{Line, Type, Typed, text},
    theme::{ActiveTheme, colour, wash},
};

/// `.kbd`'s `font: 500 10px/15px var(--font)`.
const TYPE: Type = Type::new(500., 10., Line::Px(15.), Family::Sans);

/// A key or shortcut, as a keycap: `Kbd::new("esc")`.
#[derive(IntoElement)]
pub struct Kbd {
    key: SharedString,
    on_fill: bool,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Kbd {
    pub fn new(key: impl Into<SharedString>) -> Kbd {
        Kbd {
            key: key.into(),
            on_fill: false,
            style: StyleRefinement::default(),
        }
    }

    /// On a filled (violet or ink) surface.
    pub fn on_fill(mut self, on_fill: bool) -> Kbd {
        self.on_fill = on_fill;
        self
    }
}

impl Styled for Kbd {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Kbd {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let mut kbd = div()
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(16.))
            .h(px(16.))
            .px(px(4.))
            .rounded(px(tokens::R_SM))
            .border_1()
            .type_style(TYPE);
        kbd = if self.on_fill {
            // On a filled button, in its words' own colour: white on violet, and on ink whichever way the theme turns
            // it. A wash on paper; on dark a ring, since a wash there dims the glyph against the fill (dark.css).
            let current = window.text_style().color;
            kbd.border_color(wash(current, theme.kbd_fill_ring()))
                .bg(wash(current, theme.kbd_fill_wash()))
        } else {
            kbd.border_color(colour(theme.line))
                .bg(colour(theme.chip))
                .text_color(colour(theme.kbd_ink()))
        };
        kbd.style().refine(&self.style);
        kbd.child(text(self.key))
    }
}
