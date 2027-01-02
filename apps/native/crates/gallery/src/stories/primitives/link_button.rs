//! `primitives/LinkButton`: `<LinkButton reveal? disabled? onClick>{words}</LinkButton>`.

use althar_kit::primitives::{LinkButton, LinkButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/LinkButton/LinkButton.tsx", "LinkButton");
    registry.component(
        "src/primitives/LinkButton/LinkButton.tsx",
        "LinkButton",
        link_button,
    );
}

fn link_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut link =
        LinkButton::new(props.id(), props.text("children")).props(props.de::<LinkButtonProps>());
    if let Some(on_click) = props.handler("onClick") {
        link = link.on_click(on_click.listener());
    }
    link.into_any_element()
}
