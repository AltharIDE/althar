//! `chrome/UpdateReady`: `<UpdateReady version restarting? error? onRestart? text? />`.

use althar_kit_chrome::update_ready::{UpdateReady, UpdateReadyProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/chrome/UpdateReady/UpdateReady.tsx", "UpdateReady");
    registry.component(
        "src/chrome/UpdateReady/UpdateReady.tsx",
        "UpdateReady",
        update_ready,
    );
}

fn update_ready(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut line = UpdateReady::new(props.id(), "").props(props.de::<UpdateReadyProps>());
    if let Some(on_restart) = props.handler("onRestart") {
        line = line.on_restart(move |_, _| on_restart.call(()));
    }
    line.into_any_element()
}
