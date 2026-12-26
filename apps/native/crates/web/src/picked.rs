//! An element the person pointed at on a page beside the conversation, as the overlay reads it in the page's isolated
//! world and the host checks it: a selector that finds it again, its words, where it is, and how the page drew it.
//! Everything from a page is read as untrusted: each field's kind and length are checked, and anything else is dropped.
//!
//! Ports `apps/desktop/src/main/browser/picked.ts`. Lengths are counted as JavaScript counts them, in UTF-16 code
//! units, so a limit admits the same text here as there. `Box` is `BoxRect`, since `Box` is Rust's own.

use serde_json::Value;

/// A box in the page's CSS pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BoxRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The size of the page's viewport as it was pointed at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    /// A CSS selector that finds this element, and no other, on the page as it was.
    pub selector: String,
    /// The element at a glance: its tag and first class, `span.needs`.
    pub label: String,
    /// Its words, on one line, cut short.
    pub text: String,
    /// Where it is on the page, in the page's CSS pixels from the top left of what shows.
    pub rect: BoxRect,
    /// How the page drew it: its font (size, weight, family), its colour, and the colour behind it.
    pub font: String,
    pub colour: String,
    pub background: String,
    pub page: PageSize,
}

pub struct Limits {
    pub selector: usize,
    pub label: usize,
    pub text: usize,
    pub style: usize,
}

pub const LIMITS: Limits = Limits {
    selector: 4_000,
    label: 120,
    text: 300,
    style: 120,
};

const SIDE: f64 = 100_000.0;

/// A string's length as JavaScript counts it.
pub(crate) fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The first `n` UTF-16 code units of a string, as `slice(0, n)` keeps them (never half of a pair).
pub(crate) fn cut(text: &str, n: usize) -> &str {
    let mut used = 0;
    for (at, c) in text.char_indices() {
        used += c.len_utf16();
        if used > n {
            return &text[..at];
        }
    }
    text
}

/// JavaScript's `Math.round`: halves go up.
pub(crate) fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Whether a value is what `typeof` calls an object, other than null.
pub(crate) fn is_record(value: &Value) -> bool {
    value.is_object() || value.is_array()
}

/// A string no longer than `limit` and without a NUL; null for anything else.
pub(crate) fn text_in(value: Option<&Value>, limit: usize) -> Option<&str> {
    match value {
        Some(Value::String(s)) if units(s) <= limit && !s.contains('\u{0}') => Some(s.as_str()),
        _ => None,
    }
}

fn number_in(value: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    let n = value?.as_f64()?;
    (n.is_finite() && n >= min && n <= max).then(|| js_round(n))
}

fn box_in(value: Option<&Value>) -> Option<BoxRect> {
    let value = value?;
    if !is_record(value) {
        return None;
    }
    Some(BoxRect {
        x: number_in(value.get("x"), -SIDE, SIDE)?,
        y: number_in(value.get("y"), -SIDE, SIDE)?,
        width: number_in(value.get("width"), 0.0, SIDE)?,
        height: number_in(value.get("height"), 0.0, SIDE)?,
    })
}

/// What the overlay said, as an element pointed at, where every part of it is what it should be; `None` for anything else.
pub fn picked_of(said: &Value) -> Option<Picked> {
    if !is_record(said) {
        return None;
    }
    let selector = text_in(said.get("selector"), LIMITS.selector)?;
    let label = text_in(said.get("label"), LIMITS.label)?;
    let text = text_in(said.get("text"), LIMITS.text)?;
    let font = text_in(said.get("font"), LIMITS.style)?;
    let colour = text_in(said.get("colour"), LIMITS.style)?;
    let background = text_in(said.get("background"), LIMITS.style)?;
    let rect = box_in(said.get("rect"))?;
    let page = said.get("page").filter(|p| is_record(p))?;
    let width = number_in(page.get("width"), 1.0, SIDE)?;
    let height = number_in(page.get("height"), 1.0, SIDE)?;
    if selector.is_empty() {
        return None;
    }
    Some(Picked {
        selector: selector.to_string(),
        label: label.to_string(),
        text: text.to_string(),
        rect,
        font: font.to_string(),
        colour: colour.to_string(),
        background: background.to_string(),
        page: PageSize { width, height },
    })
}

/// A crop's margin round an element, and the most it is tall, by default.
pub const CROP_MARGIN: f64 = 12.0;
pub const CROP_TALLEST: f64 = 640.0;

/// The part of the page a comment's crop shows, in the page's CSS pixels: the element and a margin round it, kept to
/// what shows of the page, and at most so tall that a long element is cropped at its top.
pub fn crop_of(rect: BoxRect, page: PageSize, margin: f64, tallest: f64) -> Option<BoxRect> {
    let x = (rect.x - margin).max(0.0);
    let y = (rect.y - margin).max(0.0);
    let right = page.width.min(rect.x + rect.width + margin);
    let bottom = page
        .height
        .min(rect.y + rect.height + margin)
        .min(y + tallest);
    if right - x < 1.0 || bottom - y < 1.0 {
        return None;
    }
    Some(BoxRect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// A box in the page's pixels, where the page is drawn `scale` times its size: as the view holds it, whole pixels round it.
pub fn scaled(b: BoxRect, scale: f64) -> BoxRect {
    let x = (b.x * scale).floor();
    let y = (b.y * scale).floor();
    BoxRect {
        x,
        y,
        width: ((b.x + b.width) * scale).ceil() - x,
        height: ((b.y + b.height) * scale).ceil() - y,
    }
}
