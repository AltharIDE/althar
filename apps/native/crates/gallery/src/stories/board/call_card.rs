//! `board/CallCard`: `<CallCard kind title because? problem? options holds? from? at? current? onOpen? next? text? />`.

use althar_kit_board::{CallCard, CallCardProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/board/CallCard/CallCard.tsx", "CallCard", call_card);
}

fn call_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = props.placed(CallCard::new(props.id(), props.de::<CallCardProps>()));
    if let Some(next) = props.node("next") {
        card = card.next(next);
    }
    if let Some(on_open) = props.handler("onOpen") {
        card = card.on_open(move |_, _| on_open.call(()));
    }
    card.into_any_element()
}
