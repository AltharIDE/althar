//! `thread/ReviewLine`: `<ReviewLine model verdict? findings? settled? live? took? defaultOpen?>{said?}</ReviewLine>`.

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    review_line::{ReviewLine, ReviewLineProps},
};
use gpui_kit::{App, IntoElement as _, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/ReviewLine/ReviewLine.tsx",
        "ReviewLine",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let line = ReviewLine::new(props.id(), props.de::<ReviewLineProps>());
    line.children(props.children()).into_el(window, cx)
}
