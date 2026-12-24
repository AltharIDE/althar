//! What the in-page driver answers with (`globalThis.__altharDriver`, in a world of its own in the page): it finds, reads
//! and prepares, and the host presses, types and scrolls with real input, so the page sees what it would from a person.
//! All of it crosses from a page's document, so the host reads each part as untrusted (`drive::read`). The script is the
//! Electron app's (`apps/desktop/src/main/browser/driving.ts`).

use crate::picked::{BoxRect, Picked};

/// An element the lead names: a reference from its last snapshot (`e12`), or a CSS selector. One of the two.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub r#ref: Option<String>,
    pub selector: Option<String>,
}

/// Why the driver couldn't do what it was asked, in words for the lead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done;

/// An element found, scrolled into view, with where to press it and how the page draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its reference, the same on every snapshot while the element stays on the page.
    pub r#ref: String,
    /// What it is, as the snapshot says: `button`, `link`, `textbox`; `generic` where it has no role.
    pub role: String,
    /// What it is called to a person using a screen reader.
    pub name: String,
    /// Its box in the page's CSS pixels from the top left of what shows, after scrolling it into view.
    pub rect: BoxRect,
    /// Where to press it: the middle of the part of it that shows.
    pub at: Point,
    /// How the comment overlay describes it: selector, label, words, size, font and colours.
    pub picked: Picked,
    /// Another element that would take a press at `at`, as `div.modal`, or `None` where the element itself would.
    pub covered: Option<String>,
    pub disabled: bool,
    /// A field the lead can type in: an input, a textarea, or a content-editable element.
    pub editable: bool,
    /// Whether any part of it shows in the viewport.
    pub in_view: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub type Located = Result<Found, Failed>;

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The tree as indented lines, `- button "Save" [ref=e12]`.
    pub text: String,
    /// How many elements it holds.
    pub nodes: f64,
    /// Whether it stopped at the limit, with more of the page unread.
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// The viewport, in CSS pixels.
    pub width: f64,
    pub height: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
    /// The whole document.
    pub content_width: f64,
    pub content_height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrolledTo {
    pub x: f64,
    pub y: f64,
    pub at_start: bool,
    pub at_end: bool,
}

pub type Scrolled = Result<ScrolledTo, Failed>;
/// What a field holds after `fill`.
pub type Filled = Result<String, Failed>;
pub type Chosen = Result<Vec<String>, Failed>;
