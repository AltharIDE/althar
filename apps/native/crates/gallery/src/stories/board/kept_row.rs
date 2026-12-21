//! `board/KeptRow`: `<KeptRow title at current? onOpen? onDone? doneHint? busy? error? />`.

use althar_kit_board::{KeptRow, KeptRowProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/board/KeptRow/KeptRow.tsx", "KeptRow", kept_row);
}

fn kept_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut row = props.placed(KeptRow::new(props.id(), props.de::<KeptRowProps>()));
    if let Some(on) = props.handler("onOpen") {
        row = row.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDone") {
        row = row.on_done(move |_, _| on.call(()));
    }
    row.into_any_element()
}
