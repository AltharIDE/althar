//! `board/WorkCard`: `<WorkCard task kind? title status? steps at seen? elapsed lead onStep? added? note? current?
//! onOpen? />`.

use althar_kit_board::{WorkCard, WorkCardProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/board/WorkCard/WorkCard.tsx", "WorkCard", work_card);
}

fn work_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = props.placed(WorkCard::new(props.id(), props.de::<WorkCardProps>()));
    if let Some(on_open) = props.handler("onOpen") {
        card = card.on_open(move |_, _| on_open.call(()));
    }
    card.into_any_element()
}
