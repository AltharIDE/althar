//! What the web kit takes as a `ReactNode` where it is most often words: words, laid out as the element's own text
//! (wrapped, cut and coloured by its CSS), or anything else GPUI draws.

use althar_kit::css::El;
use gpui_kit::{AnyElement, IntoElement, SharedString};

/// A `ReactNode`: words, or an element.
pub enum Said {
    Words(SharedString),
    Element(AnyElement),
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
            Said::Element(_) => None,
        }
    }

    /// Puts it in `el`, as its child.
    pub fn into(self, el: El) -> El {
        match self {
            Said::Words(words) => el.text(words),
            Said::Element(element) => el.element(element),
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

impl From<AnyElement> for Said {
    fn from(element: AnyElement) -> Said {
        Said::Element(element)
    }
}
