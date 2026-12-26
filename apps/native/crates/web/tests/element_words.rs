//! Ports `apps/desktop/tests/main/browser/elementWords.test.ts`: an element in words, as a comment says what it is on
//! and as the lead reads the element it clicked.
//!
//! Skipped: "is the wording a comment’s message uses, so the lead reads the same from a click as from a comment".
//! It compares `elementLine` with the renderer's `commentsText` and `text.on`/`text.sized` (the window's composer,
//! `renderer/shared/composer/comments`), which this crate doesn't have; the first half of it, that `elementLine` and
//! `selectorLine` are `onLine` and the words' `selector`, is held by the other cases.

use althar_web::element_words::{element_line, on_line, selector_line, size_line, sized};
use althar_web::picked::{BoxRect, PageSize, Picked};

fn picked(text: &str) -> Picked {
    Picked {
        selector: "span.needs".into(),
        label: "span.needs".into(),
        text: text.into(),
        rect: BoxRect {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 24.0,
        },
        font: "12px · 400 · Inter Variable".into(),
        colour: "#8f887e".into(),
        background: "#ffffff".into(),
        page: PageSize {
            width: 1280.0,
            height: 800.0,
        },
    }
}

#[test]
fn says_a_size_as_width_by_height() {
    assert_eq!(sized(320.0, 120.0), "320 × 120");
    assert_eq!(size_line(&picked("x64 and arm64")), "80 × 24");
}

#[test]
fn says_what_it_is_on_the_element_at_a_glance_its_words_where_it_has_any_and_its_size() {
    assert_eq!(
        element_line(&picked("x64 and arm64")),
        "On `span.needs` (“x64 and arm64”), 80 × 24"
    );
    assert_eq!(element_line(&picked("")), "On `span.needs`, 80 × 24");
    assert_eq!(
        on_line("button#save", "Save", "64 × 32"),
        "On `button#save` (“Save”), 64 × 32"
    );
}

#[test]
fn says_the_selector_that_finds_it_again() {
    assert_eq!(
        selector_line("section > span.needs"),
        "Selector: `section > span.needs`"
    );
}
