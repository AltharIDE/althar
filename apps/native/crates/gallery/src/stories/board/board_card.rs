//! `board/BoardCard`: `<BoardCard status? word kind? local? artifact? at? title why? … object? foot? next? corner?
//! onOpen? onOpenStartedBy? />`.

use althar_kit_board::{BoardCard, BoardCardProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/board/BoardCard/BoardCard.tsx", "BoardCard", board_card);
}

fn board_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = props.placed(BoardCard::new(props.id(), props.de::<BoardCardProps>()));
    // The window's own words for its kind (`text.kind.review`), where the story translates them.
    if let Some(words) = props
        .at("text")
        .and_then(|text| text.at("kind"))
        .and_then(|kinds| kinds.str(props.str("kind")?).map(str::to_owned))
    {
        card = card.kind_words(words);
    }
    if let Some(object) = props.node("object") {
        card = card.object(object);
    }
    if let Some(foot) = props.node("foot") {
        card = card.foot(foot);
    }
    let next = props.nodes("next");
    if !next.is_empty() {
        card = card.next(next.into_iter().map(IntoElement::into_any_element));
    }
    if let Some(corner) = props.node("corner") {
        card = card.corner(corner);
    }
    if let Some(on_open) = props.handler("onOpen") {
        card = card.on_open(move |_, _| on_open.call(()));
    }
    if let Some(on_open) = props.handler("onOpenStartedBy") {
        card = card.on_open_started_by(move |_, _| on_open.call(()));
    }
    card.into_any_element()
}
