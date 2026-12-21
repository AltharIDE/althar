//! `board/SettledRow`: `<SettledRow outcome task kind? title meta? at current? onOpen? action? error? />`.

use althar_kit_board::{SettledRow, SettledRowProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/board/SettledRow/SettledRow.tsx",
        "SettledRow",
        settled_row,
    );
}

fn settled_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut row = props.placed(SettledRow::new(props.id(), props.de::<SettledRowProps>()));
    if let Some(on) = props.handler("onOpen") {
        row = row.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = props.at("action").and_then(|a| a.handler("onAction")) {
        row = row.on_action(move |_, _| on.call(()));
    }
    row.into_any_element()
}
