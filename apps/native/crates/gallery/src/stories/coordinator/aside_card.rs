//! `coordinator/AsideCard`: `<AsideCard task title state result? onOpen? />`.

use althar_kit_coordinator::{AsideCard, AsideCardProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/coordinator/AsideCard/AsideCard.tsx",
        "AsideCard",
        aside_card,
    );
}

fn aside_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = AsideCard::new(props.id(), props.de::<AsideCardProps>());
    if let Some(on) = props.handler("onOpen") {
        card = card.on_open(move |task, _, _| on.call(task.to_string()));
    }
    card.into_any_element()
}
