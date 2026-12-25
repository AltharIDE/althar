//! Type: what every part inherits from the kit's root (`.ch-root` in base.css), and a part's own `font` shorthand,
//! `letter-spacing` and `text-transform`.
//!
//! A part draws its words as GPUI draws any, a string or a `StyledText` for runs of several looks, and GPUI sets them as
//! Chromium does (apps/native/vendor/README.md): each letter spaced, each weight exact, the line box, baseline, wrapping
//! and "…" where Chromium puts them. So an editor or a markdown view the kit borrows sets its words the same way. What
//! the kit adds is what CSS says and GPUI's style doesn't: the type scale from the tokens, set as the `font` shorthand
//! sets it, and `text-transform`, which a part does to the words it draws.

pub mod clamp;
pub mod inline;
mod rich;
pub mod selection;
pub mod words;

pub use selection::{Selection, selectable};

use gpui_kit::{
    AbsoluteLength, DefiniteLength, FontWeight, OverflowWrap, SharedString, Styled, px, relative,
};

use crate::{
    fonts::{self, Family},
    theme::{Theme, colour},
};

/// A `line-height`: in px, or times the font's size, which is what a bare number means in CSS and what an element
/// inherits as such, so each size below works it out against its own font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    Px(f32),
    Times(f32),
}

impl From<Line> for DefiniteLength {
    fn from(line: Line) -> DefiniteLength {
        match line {
            Line::Px(height) => px(height).into(),
            Line::Times(times) => relative(times),
        }
    }
}

/// The `font` shorthand: `font: 500 10px/15px var(--font)` is `Type::new(500., 10., Line::Px(15.), Family::Sans)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub weight: f32,
    pub size: f32,
    pub line: Line,
    pub family: Family,
}

impl Type {
    pub const fn new(weight: f32, size: f32, line: Line, family: Family) -> Type {
        Type {
            weight,
            size,
            line,
            family,
        }
    }
}

/// A `letter-spacing`: in px, or in ems of the font of the part that sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tracking {
    Px(f32),
    Em(f32),
}

/// The root's `letter-spacing: -0.005em`, which at its 13px every word inherits as -0.065px.
pub const ROOT_TRACKING: Tracking = Tracking::Em(althar_tokens::root::LETTER_SPACING);

/// Type on anything styled.
pub trait Typed: Styled + Sized {
    /// The kit's root type (`.ch-root`): Inter at 13px on 1.45, in the first ink, with its alternates and its
    /// letter-spacing, and its `overflow-wrap: break-word`, under which a word wider than its line breaks. Whatever is drawn
    /// inside inherits it, as a part inherits `.ch-root` in the web kit.
    fn root_type(mut self, theme: &Theme) -> Self {
        use althar_tokens::root;
        self = self.family(Family::Sans);
        let style = self.text_style();
        style.font_features = Some(fonts::root_features());
        style.font_size = Some(AbsoluteLength::Pixels(px(root::FONT_SIZE)));
        style.line_height = Some(Line::Times(root::LINE_HEIGHT).into());
        style.font_weight = Some(FontWeight::NORMAL);
        style.color = Some(colour(root::ink(theme.tokens)));
        self.overflow_wrap(OverflowWrap::BreakWord)
            .tracking(ROOT_TRACKING)
    }

    /// A part's `font` shorthand. As in CSS, it sets the weight, size, line height and family, and nothing else.
    fn type_style(mut self, font: Type) -> Self {
        self = self.family(font.family);
        let style = self.text_style();
        style.font_weight = Some(FontWeight(font.weight));
        style.font_size = Some(AbsoluteLength::Pixels(px(font.size)));
        style.line_height = Some(font.line.into());
        self
    }

    /// `font-family`: the stack's first, and the rest to fall back on.
    fn family(mut self, family: Family) -> Self {
        let style = self.text_style();
        style.font_family = Some(family.name());
        style.font_fallbacks = Some(family.fallbacks());
        self
    }

    /// `letter-spacing`, which what the part holds inherits as CSS passes it down: an em is the part's own font size,
    /// worked out where it's set, and what inherits it keeps the length whatever its own size.
    fn tracking(self, tracking: Tracking) -> Self {
        match tracking {
            Tracking::Px(spacing) => self.letter_spacing(px(spacing)),
            Tracking::Em(em) => self.letter_spacing_em(em),
        }
    }
}

impl<E: Styled> Typed for E {}

/// `text-transform`, done to the words a part draws, as CSS draws them: GPUI's style has no transform, and the kit's
/// parts transform only their own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// `uppercase`.
    Upper,
    /// `lowercase`.
    Lower,
    /// `capitalize`: the first letter or digit of each word, past any punctuation it opens with.
    Capitalize,
}

impl Case {
    /// The words as this case draws them: Unicode's full case mapping, as a browser's (`ß` is `SS` in capitals).
    pub fn of(self, words: &str) -> SharedString {
        match self {
            Case::Upper => words.to_uppercase().into(),
            Case::Lower => words.to_lowercase().into(),
            Case::Capitalize => {
                let mut cased = String::with_capacity(words.len());
                let mut at_start = true;
                for letter in words.chars() {
                    if letter.is_alphanumeric() {
                        match at_start {
                            true => cased.extend(letter.to_uppercase()),
                            false => cased.push(letter),
                        }
                        at_start = false;
                    } else {
                        cased.push(letter);
                        at_start |= letter.is_whitespace();
                    }
                }
                cased.into()
            }
        }
    }
}

/// Paints words a page draws but doesn't hold, as a `text-stroke` round some or a list's marker: a test that reads what
/// was painted, or a capture, isn't told of them.
pub fn unread<R>(
    window: &mut gpui_kit::Window,
    paint: impl FnOnce(&mut gpui_kit::Window) -> R,
) -> R {
    #[cfg(any(test, feature = "test-support"))]
    let kept = window.painted_text_mut().map(|lines| lines.len());
    let painted = paint(window);
    #[cfg(any(test, feature = "test-support"))]
    if let (Some(kept), Some(lines)) = (kept, window.painted_text_mut()) {
        lines.truncate(kept);
    }
    painted
}

/// Paints words whose colour carries how faded they are, `alpha`, as a drawing on a canvas fades its own: a test or a
/// capture reads their ink and their opacity apart, as an element's that fades.
pub fn faded<R>(
    window: &mut gpui_kit::Window,
    alpha: f32,
    paint: impl FnOnce(&mut gpui_kit::Window) -> R,
) -> R {
    #[cfg(any(test, feature = "test-support"))]
    let kept = window.painted_text_mut().map(|lines| lines.len());
    let painted = paint(window);
    #[cfg(any(test, feature = "test-support"))]
    if let (Some(kept), Some(lines), true) = (kept, window.painted_text_mut(), alpha > 0.) {
        for line in &mut lines[kept..] {
            line.color.a = (line.color.a / alpha).min(1.);
            line.opacity *= alpha;
        }
    }
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = alpha;
    painted
}

#[cfg(test)]
mod tests {
    use super::Case;

    #[test]
    fn cases_words_as_css_does() {
        assert_eq!(Case::Upper.of("esc ⌘p straße"), "ESC ⌘P STRASSE");
        assert_eq!(Case::Lower.of("ON FILL"), "on fill");
        assert_eq!(Case::Capitalize.of("on  ink 2x"), "On  Ink 2x");
        assert_eq!(Case::Capitalize.of("(on) don't"), "(On) Don't");
    }
}
