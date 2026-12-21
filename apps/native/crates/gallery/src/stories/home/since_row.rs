//! `home/SinceRow`: `<SinceRow icon project? task? what detail? at onOpen? />`, and its stories' width.

use althar_kit_home::{SinceRow, SinceRowProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/SinceRow/SinceRow.tsx", "SinceRow", since_row);
    registry.class(
        "src/home/SinceRow/SinceRow.stories.module.css#width",
        "width: 700px; max-width: 100%",
    );
}

fn since_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut row = SinceRow::new(props.id(), props.de::<SinceRowProps>());
    if let Some(on_open) = props.handler("onOpen") {
        row = row.on_open(move |_, _| on_open.call(()));
    }
    row.into_any_element()
}
