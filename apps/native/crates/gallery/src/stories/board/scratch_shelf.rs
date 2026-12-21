//! `board/ScratchShelf`: `<ScratchShelf chats onOpen onClear? defaultOpen? />`.

use althar_kit_board::{ScratchShelf, ScratchShelfProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/board/ScratchShelf/ScratchShelf.tsx",
        "ScratchShelf",
        scratch_shelf,
    );
}

fn scratch_shelf(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut shelf = props.placed(ScratchShelf::new(
        props.id(),
        props.de::<ScratchShelfProps>(),
    ));
    if let Some(on) = props.handler("onOpen") {
        shelf = shelf.on_open(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onClear") {
        shelf = shelf.on_clear(move |id, _, _| on.call(id.to_string()));
    }
    shelf.into_any_element()
}
