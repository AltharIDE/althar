//! `primitives/Button`: `<Button variant? size? icon? trailingIcon? kbd? busy? disabled? type? aria-label? onClick>{words}
//! </Button>`.

use althar_kit::primitives::{Button, ButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/Button/Button.tsx", "Button");
    registry.component("src/primitives/Button/Button.tsx", "Button", button);
}

fn button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut button =
        Button::new(props.id(), props.text("children")).props(props.de::<ButtonProps>());
    // What its words run on into: an element among its children (`Effort: High <Icon …/>`).
    for node in props.nodes("children") {
        if node.element().is_some() {
            button = button.inline(node);
        }
    }
    if let Some(on_click) = props.handler("onClick") {
        button = button.on_click(on_click.listener());
    }
    if let Some(label) = props.str("aria-label") {
        button = button.aria_label(label.to_owned());
    }
    button
        .submit(props.str("type") == Some("submit"))
        .into_any_element()
}
