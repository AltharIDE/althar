//! `dock/ListPeek`: `<ListPeek about? sections onOpen? action? />`.

use althar_kit_dock::{ListPeek, ListPeekProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/dock/ListPeek/ListPeek.tsx", "ListPeek", list_peek);
}

fn list_peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut peek = ListPeek::new(props.id(), props.de::<ListPeekProps>());
    if let Some(action) = props.node("action") {
        peek = peek.action(action);
    }
    if let Some(on_open) = props.handler("onOpen") {
        peek = peek.on_open(move |id, _, _| on_open.call(id.to_string()));
    }
    peek.into_any_element()
}
