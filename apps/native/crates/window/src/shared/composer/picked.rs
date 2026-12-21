//! What the comments need of the browser's words: an element the person pointed at, the sizes a page can be drawn at, and
//! an address as the bar shows it (the renderer's `main/browser/{picked,devices,addresses,elementWords}.ts`, the parts a
//! comment reads). Read as untrusted: its kind and its length are checked, and anything else is dropped.
//!
//! The browser's own area owns these; they stand here until it is ported.

use althar_words::words;
use serde_json::{Value, json};

/// A box in the page's CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// An element the person pointed at on a page beside the conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    /// A CSS selector that finds this element, and no other, on the page as it was.
    pub selector: String,
    /// The element at a glance: its tag and first class, `span.needs`.
    pub label: String,
    /// Its words, on one line, cut short.
    pub text: String,
    pub rect: Rect,
    /// How the page drew it: its font, its colour, and the colour behind it.
    pub font: String,
    pub colour: String,
    pub background: String,
    /// The size of the page's viewport as it was pointed at.
    pub page: (f64, f64),
}

const SIDE: f64 = 100_000.0;

fn text_in(value: Option<&Value>, limit: usize) -> Option<String> {
    let text = value?.as_str()?;
    (text.chars().count() <= limit && !text.contains('\0')).then(|| text.to_owned())
}

fn number_in(value: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number >= min && number <= max).then(|| number.round())
}

/// What the overlay said, as an element pointed at, where every part of it is what it should be; none for anything else.
pub fn picked_of(said: &Value) -> Option<Picked> {
    let said = said.as_object()?;
    let rect = said.get("rect")?.as_object()?;
    let page = said.get("page")?.as_object()?;
    let selector = text_in(said.get("selector"), 4_000).filter(|selector| !selector.is_empty())?;
    Some(Picked {
        selector,
        label: text_in(said.get("label"), 120)?,
        text: text_in(said.get("text"), 300)?,
        font: text_in(said.get("font"), 120)?,
        colour: text_in(said.get("colour"), 120)?,
        background: text_in(said.get("background"), 120)?,
        rect: Rect {
            x: number_in(rect.get("x"), -SIDE, SIDE)?,
            y: number_in(rect.get("y"), -SIDE, SIDE)?,
            width: number_in(rect.get("width"), 0.0, SIDE)?,
            height: number_in(rect.get("height"), 0.0, SIDE)?,
        },
        page: (
            number_in(page.get("width"), 1.0, SIDE)?,
            number_in(page.get("height"), 1.0, SIDE)?,
        ),
    })
}

/// A picked element as the overlay said it.
pub fn picked_json(picked: &Picked) -> Value {
    json!({
        "selector": picked.selector, "label": picked.label, "text": picked.text,
        "rect": { "x": picked.rect.x, "y": picked.rect.y, "width": picked.rect.width, "height": picked.rect.height },
        "font": picked.font, "colour": picked.colour, "background": picked.background,
        "page": { "width": picked.page.0, "height": picked.page.1 },
    })
}

/// The sizes a page beside the conversation can be drawn at: the panel's own, or a device's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewport {
    Fit,
    Desktop,
    Laptop,
    Tablet,
    Phone,
}

impl Viewport {
    pub fn of(name: &str) -> Option<Viewport> {
        Some(match name {
            "fit" => Viewport::Fit,
            "desktop" => Viewport::Desktop,
            "laptop" => Viewport::Laptop,
            "tablet" => Viewport::Tablet,
            "phone" => Viewport::Phone,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Viewport::Fit => "fit",
            Viewport::Desktop => "desktop",
            Viewport::Laptop => "laptop",
            Viewport::Tablet => "tablet",
            Viewport::Phone => "phone",
        }
    }

    /// A device's size, or none for the panel's own.
    pub fn device(self) -> Option<(f64, f64)> {
        match self {
            Viewport::Fit => None,
            Viewport::Desktop => Some((1440.0, 900.0)),
            Viewport::Laptop => Some((1280.0, 800.0)),
            Viewport::Tablet => Some((820.0, 1180.0)),
            Viewport::Phone => Some((390.0, 844.0)),
        }
    }
}

/// `width × height`.
pub fn sized(width: f64, height: f64) -> String {
    format!("{width} × {height}")
}

/// An element's size as its box says it.
pub fn size_line(picked: &Picked) -> String {
    sized(picked.rect.width, picked.rect.height)
}

/// What something is on: the element at a glance, its words where it has any, and a size.
pub fn on_line(label: &str, said: &str, size: &str) -> String {
    words().main.app.elements.on(label, said, size)
}

/// The element a comment is on.
pub fn element_line(picked: &Picked) -> String {
    on_line(&picked.label, &picked.text, &size_line(picked))
}

/// The selector that finds it again.
pub fn selector_line(selector: &str) -> String {
    words().main.app.elements.selector(selector)
}

/// A host on this computer: localhost and its names, and the loopback addresses.
fn is_local_host(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "127.0.0.1"
        || host == "0.0.0.0"
        || bare == "::1"
        || (host.starts_with("127.")
            && host.split('.').count() == 4
            && host.split('.').all(|part| {
                !part.is_empty() && part.len() <= 3 && part.bytes().all(|b| b.is_ascii_digit())
            }))
}

/// An address as the bar shows it: the host and what follows, without `https://` or a lone `/`.
pub fn shown_address(address: &str) -> String {
    let (secure, rest) = if let Some(rest) = address.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = address.strip_prefix("http://") {
        (false, rest)
    } else {
        return address.to_owned();
    };
    let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(at);
    if host.is_empty() {
        return address.to_owned();
    }
    let name = host
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host, |(name, _)| name);
    let tail = if tail == "/" { "" } else { tail };
    let scheme = if !secure && !is_local_host(&name.to_lowercase()) {
        "http://"
    } else {
        ""
    };
    format!("{scheme}{host}{tail}")
}
