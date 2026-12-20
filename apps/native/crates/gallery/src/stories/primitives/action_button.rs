//! `primitives/ActionButton`: `<ActionButton icon? trailingIcon? kbd? tone? size? flush? aria-label? onClick>{words?}`.

use althar_kit::primitives::{ActionButton, ActionButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline(
        "src/primitives/ActionButton/ActionButton.tsx",
        "ActionButton",
    );
    registry.component(
        "src/primitives/ActionButton/ActionButton.tsx",
        "ActionButton",
        action_button,
    );
}

fn action_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let words = props.text("children");
    let label = (!words.is_empty()).then_some(words);
    let mut action = ActionButton::from_props(props.id(), label, props.de::<ActionButtonProps>());
    if let Some(on_click) = props.handler("onClick") {
        action = action.on_click(on_click.listener());
    }
    action.into_any_element()
}
