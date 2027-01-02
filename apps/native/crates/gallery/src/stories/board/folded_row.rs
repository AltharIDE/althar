//! `board/FoldedRow`: `<FoldedRow title into at? current? resuming? onOpen? onOpenInto? onResume? />`.

use althar_kit_board::{FoldedRow, FoldedRowProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/board/FoldedRow/FoldedRow.tsx", "FoldedRow", folded_row);
}

fn folded_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut row = props.placed(FoldedRow::new(props.id(), props.de::<FoldedRowProps>()));
    if let Some(on) = props.handler("onOpen") {
        row = row.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenInto") {
        row = row.on_open_into(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onResume") {
        row = row.on_resume(move |_, _| on.call(()));
    }
    row.into_any_element()
}
