//! `chrome/ChromeButton`: `<ChromeButton icon label expanded? compact? kbd? mark? count? onClick>`.

use althar_kit_chrome::chrome_button::{ChromeButton, ChromeButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/chrome/ChromeButton/ChromeButton.tsx";

pub fn register(registry: &mut Registry) {
    registry.inline(MODULE, "ChromeButton");
    registry.component(MODULE, "ChromeButton", chrome_button);
}

pub(crate) fn chrome_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut button = ChromeButton::from_props(props.id(), props.de::<ChromeButtonProps>());
    if let Some(label) = props.str("aria-label") {
        button = button.aria_label(label.to_string());
    }
    if let Some(on_click) = props.handler("onClick") {
        button = button.on_click(on_click.listener());
    }
    button.into_any_element()
}
