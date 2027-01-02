//! `chrome/RunButton`: `<RunButton targets onRun onStop onOpen onClear? onAdd onEdit onTerminal? defaultOpen?>`.

use althar_kit_chrome::run_button::{RunButton, RunButtonProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/chrome/RunButton/RunButton.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RunButton", run_button);
    registry.inline(MODULE, "RunButton");
}

/// The button from a story's props, each handler recording its calls.
pub fn run_button(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut button = RunButton::new(props.id(), props.de::<RunButtonProps>());
    if let Some(on) = props.handler("onRun") {
        button = button.on_run(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onStop") {
        button = button.on_stop(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onOpen") {
        button = button.on_open(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onClear") {
        button = button.on_clear(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onAdd") {
        button = button.on_add(move |way, _, _| on.call([way.as_str()]));
    }
    if let Some(on) = props.handler("onEdit") {
        button = button.on_edit(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTerminal") {
        button = button.on_terminal(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenChange") {
        button = button.on_open_change(move |open, _, _| on.call([open]));
    }
    button.into_any_element()
}
