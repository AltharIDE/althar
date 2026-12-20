//! The kit's fonts: Inter and JetBrains Mono from the files the web kit loads (@fontsource-variable), one static file
//! per weight its CSS asks for, made by `scripts/fonts.py` (which says why: GPUI draws a variable font only at its
//! default weight). A family is named as the CSS names it, and falls back glyph by glyph through the rest of its token's
//! stack, as a browser does past a font's unicode-range: so ↵ and ⌘, which the web kit's files leave out, come from the
//! same font on both sides.

mod files;

use std::borrow::Cow;

use althar_tokens as tokens;
use gpui_kit::{App, FontFallbacks, FontFeatures, SharedString};

/// Loads every file into the app's text system. Fonts are only read; they cost their bytes, which the binary holds.
pub fn load(cx: &mut App) {
    let fonts = files::FILES
        .iter()
        .map(|(_, _, bytes)| Cow::Borrowed(*bytes))
        .collect();
    // The files are the kit's own, checked when they are made: one that fails to load is a broken build.
    cx.text_system()
        .add_fonts(fonts)
        .expect("the kit's fonts load");
}

/// One of the kit's font stacks, as a `font-family` token names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// `--font`: Inter, for everything but code.
    Sans,
    /// `--mono`: JetBrains Mono, for code, commands, paths and labels set like them.
    Mono,
}

impl Family {
    /// The stack, first choice first.
    pub fn stack(self) -> &'static [&'static str] {
        match self {
            Family::Sans => tokens::FONT,
            Family::Mono => tokens::MONO,
        }
    }

    /// The family GPUI draws with: the stack's first, which the kit loads itself.
    pub fn name(self) -> SharedString {
        SharedString::new_static(self.stack()[0])
    }

    /// What a glyph the first family hasn't falls back to: the rest of the stack, in order. Names the system doesn't
    /// have are passed over, as a browser passes over them.
    pub fn fallbacks(self) -> FontFallbacks {
        FontFallbacks::from_fonts(
            self.stack()[1..]
                .iter()
                .map(|name| name.to_string())
                .collect(),
        )
    }
}

/// `font-feature-settings` as the kit's root sets it (base.css): Inter's alternates. The web kit's files don't carry
/// these features (Google's subsets drop them), so on both sides they change nothing; they are set so the day the
/// files carry them, both sides change together.
pub fn root_features() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(
        tokens::root::FONT_FEATURES
            .iter()
            .map(|(tag, value)| (tag.to_string(), *value))
            .collect(),
    ))
}
