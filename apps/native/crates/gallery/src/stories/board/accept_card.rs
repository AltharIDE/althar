//! `board/AcceptCard`: `<AcceptCard task title prs? host? branch? checks? at? note? current? onOpen? text? />`.

use althar_kit_board::{AcceptCard, AcceptCardProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/board/AcceptCard/AcceptCard.tsx",
        "AcceptCard",
        accept_card,
    );
}

fn accept_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = props.placed(AcceptCard::new(props.id(), props.de::<AcceptCardProps>()));
    if props
        .at("text")
        .and_then(|text| text.function("number"))
        .is_some()
    {
        card = card.number_words(|n| format!("!{n}"));
    }
    if let Some(on_open) = props.handler("onOpen") {
        card = card.on_open(move |_, _| on_open.call(()));
    }
    card.into_any_element()
}
