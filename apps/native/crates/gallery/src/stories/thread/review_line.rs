//! `thread/ReviewLine`: `<ReviewLine model verdict? findings? settled? live? took? defaultOpen?>{said?}</ReviewLine>`.

use althar_kit_thread::review_line::{ReviewLine, ReviewLineProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/ReviewLine/ReviewLine.tsx",
        "ReviewLine",
        review_line,
    );
}

fn review_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let line = ReviewLine::new(props.id(), props.de::<ReviewLineProps>());
    line.children(props.children()).into_any_element()
}
