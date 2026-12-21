//! `chrome/WindowButtons`: `<WindowButtons look? tone? buttons? side? maximized? onClose onMinimize onToggleMaximize>`.

use althar_kit_chrome::window_buttons::{WindowButtons, WindowButtonsProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/chrome/WindowButtons/WindowButtons.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "WindowButtons", window_buttons);
}

pub(crate) fn window_buttons(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut buttons = WindowButtons::from_props(props.id(), props.de::<WindowButtonsProps>());
    if let Some(on) = props.handler("onClose") {
        buttons = buttons.on_close(on.listener());
    }
    if let Some(on) = props.handler("onMinimize") {
        buttons = buttons.on_minimize(on.listener());
    }
    if let Some(on) = props.handler("onToggleMaximize") {
        buttons = buttons.on_toggle_maximize(on.listener());
    }
    // The bar's padding at its ends, where a bar round it sets it (`--bar-pad-start`, `--bar-pad-end`).
    let pad = |name: &str| {
        props
            .var(name)
            .and_then(|value| props.css_px(&value))
            .unwrap_or(12.)
    };
    buttons
        .bar_pad(pad("--bar-pad-start"), pad("--bar-pad-end"))
        .into_any_element()
}
