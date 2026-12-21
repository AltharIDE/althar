//! What the lead and the coordinator do on a page beside their conversation: the shapes the in-page driver (run in
//! the page's isolated world) answers in, and the host asks in. Everything the driver returns crosses from a page's
//! document to the host, so the host reads each part as untrusted (`drive::read`). Ports
//! `apps/desktop/src/main/browser/driving.ts`.
//!
//! TypeScript's `X | Failed` is `Result<X, Failed>` here. The driver's methods are the in-page script's: the trait
//! says them, and the host that runs the script (CEF, over the DevTools protocol) implements it.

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
pub type Described = Result<Picked, Failed>;

/// Where a scroll goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollTo {
    Top,
    Bottom,
    Up,
    Down,
}

/// What `has` looks for on the page: words on it, a selector's element, or a reference's. All the given must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub text: Option<String>,
    pub selector: Option<String>,
    pub r#ref: Option<String>,
}

/// The in-page driver, `globalThis.__altharDriver` in the page's isolated world. It reads and prepares; the host
/// presses, types and scrolls with real input events, so the page sees what it would from a person.
pub trait Driver {
    /// The page's accessibility tree with references, all of it or one element's subtree, stopping at `limit` elements.
    fn snapshot(&self, scope: Option<&Target>, limit: usize) -> Result<Snapshot, Failed>;
    /// Finds an element, scrolling it into view when `scroll` is set.
    fn locate(&self, target: &Target, scroll: bool) -> Located;
    /// Gives it the page's focus, so keys and inserted text go to it.
    fn focus(&self, target: &Target) -> Result<Done, Failed>;
    /// Selects what a field holds, so text inserted replaces it.
    fn select_all(&self, target: &Target) -> Result<Done, Failed>;
    /// Sets a field's value as typing would and tells the page (`input`, `change`), for where real typing didn't take.
    fn fill(&self, target: &Target, text: &str, replace: bool) -> Filled;
    /// What a field holds now, or `None` where it holds nothing a person types.
    fn value_of(&self, target: &Target) -> Option<String>;
    /// Chooses the options of a `select` by label or value.
    fn select(&self, target: &Target, values: &[String]) -> Chosen;
    /// Scrolls the page, or an element: to its top or bottom, a page up or down, or by pixels (positive is down).
    fn scroll(&self, target: Option<&Target>, to: Option<ScrollTo>, by: Option<f64>) -> Scrolled;
    /// Whether what is asked for is on the page now.
    fn has(&self, query: &Query) -> bool;
    /// How the comment overlay describes an element.
    fn describe(&self, target: &Target) -> Described;
    /// How many presses, keys and wheel turns the page has had from a real input device (`isTrusted`), since this
    /// document began. The host counts its own and yields when there are more: that is the person.
    fn input(&self) -> f64;
    /// The page's viewport and document, in CSS pixels.
    fn layout(&self) -> Layout;
    /// Outlines a box for a moment, for the person to see where the lead is. Nothing in the page changes or hears of it.
    fn mark(&self, rect: BoxRect);
    /// Takes the lead's outlines away at once, so a picture of the page shows the page alone; how many there were.
    fn unmark(&self) -> usize;
}
