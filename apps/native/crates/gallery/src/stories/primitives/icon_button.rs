//! `primitives/IconButton`: `<IconButton icon label size? tone? busy? progress? disabled? aria-pressed? onClick>`.

use althar_kit::primitives::{IconButton, IconButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/IconButton/IconButton.tsx", "IconButton");
    registry.component(
        "src/primitives/IconButton/IconButton.tsx",
        "IconButton",
        icon_button,
    );
}

fn icon_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut button = IconButton::from_props(props.id(), props.de::<IconButtonProps>());
    if let Some(on_click) = props.handler("onClick") {
        button = button.on_click(on_click.listener());
    }
    button.into_any_element()
}
