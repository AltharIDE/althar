//! `primitives/Button`: `<Button variant? size? icon? trailingIcon? kbd? busy? disabled? onClick>{words}</Button>`.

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
    if let Some(on_click) = props.handler("onClick") {
        button = button.on_click(on_click.listener());
    }
    button.into_any_element()
}
