//! An element in words: how a comment says what it is on, and how the lead reads the element it clicked, so both
//! read the same. Ports `apps/desktop/src/main/browser/elementWords.ts`; the wording is `@althar/words`'
//! `main.app.elements`, read through `althar_words`.

use crate::picked::Picked;

/// A width and a height as a person says a size: `320 × 120`.
pub fn sized(width: f64, height: f64) -> String {
    format!("{} × {}", num(width), num(height))
}

/// A number as JavaScript prints it in a template: whole numbers without a point.
pub(crate) fn num(n: f64) -> String {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// An element's size as its box says it.
pub fn size_line(picked: &Picked) -> String {
    sized(picked.rect.width, picked.rect.height)
}

/// What something is on: the element at a glance, its words where it has any, and a size, ``On `span.needs` (“x64”), 80 × 24``.
pub fn on_line(label: &str, said: &str, size: &str) -> String {
    althar_words::words()
        .main
        .app
        .elements
        .on(label, said, size)
}

/// The element a comment, or a click, is on: ``On `span.needs` (“x64”), 80 × 24``.
pub fn element_line(picked: &Picked) -> String {
    on_line(&picked.label, &picked.text, &size_line(picked))
}

/// The selector that finds it again, ``Selector: `span.needs` ``.
pub fn selector_line(selector: &str) -> String {
    althar_words::words().main.app.elements.selector(selector)
}
