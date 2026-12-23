//! What the web kit takes as a `ReactNode` where it is most often words: words, laid out as the element's own text
//! (wrapped, cut and coloured by its CSS), or anything else GPUI draws.

use althar_kit::css::El;
use gpui_kit::{AnyElement, IntoElement, SharedString};

/// A `ReactNode`: words, or an element.
pub enum Said {
    Words(SharedString),
    Element(AnyElement),
    /// Words with things among them in the same lines, as a link at a sentence's end.
    Line(Vec<Bit>),
}

/// One run of a [`Said::Line`]: words, or something that sits in the line as an inline box does.
pub enum Bit {
    Words(SharedString),
    Inline(AnyElement),
    /// A span of the same line with a class of its own, as `<span className={s.ends}>` among the words.
    Span(Box<El>),
}

impl Said {
    /// An element that isn't words.
    pub fn element(element: impl IntoElement) -> Said {
        Said::Element(element.into_any_element())
    }

    /// Its words, where it is words.
    pub fn words(&self) -> Option<&SharedString> {
        match self {
            Said::Words(words) => Some(words),
            Said::Element(_) | Said::Line(_) => None,
        }
    }

    /// Puts it in `el`, as its child.
    pub fn into(self, el: El) -> El {
        match self {
            Said::Words(words) => el.text(words),
            Said::Element(element) => el.element(element),
            Said::Line(bits) => bits.into_iter().fold(el, |el, bit| match bit {
                Bit::Words(words) => el.text(words),
                Bit::Inline(element) => el.inline(element),
                Bit::Span(span) => el.child(*span),
            }),
        }
    }
}

impl From<&'static str> for Said {
    fn from(words: &'static str) -> Said {
        Said::Words(words.into())
    }
}

impl From<String> for Said {
    fn from(words: String) -> Said {
        Said::Words(words.into())
    }
}

impl From<SharedString> for Said {
    fn from(words: SharedString) -> Said {
        Said::Words(words)
    }
}

/// An element of the web's, which lies in its line as its CSS has it: an `inline-flex` box on the words' baseline.
impl From<El> for Said {
    fn from(element: El) -> Said {
        Said::Line(vec![Bit::Span(Box::new(element))])
    }
}

impl From<AnyElement> for Said {
    fn from(element: AnyElement) -> Said {
        Said::Element(element)
    }
}
