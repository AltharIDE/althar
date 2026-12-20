//! `primitives/ResizeHandle`: `<ResizeHandle value min max label edge? step? onChange onCommit? onReset?>`.

use althar_kit::primitives::{ResizeHandle, ResizeHandleProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/ResizeHandle/ResizeHandle.tsx",
        "ResizeHandle",
        resize_handle,
    );
}

fn resize_handle(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut handle = ResizeHandle::new(props.id(), props.de::<ResizeHandleProps>());
    if let Some(on) = props.handler("onChange") {
        handle = handle.on_change(move |width, _, _| on.call([width]));
    }
    if let Some(on) = props.handler("onCommit") {
        handle = handle.on_commit(move |width, _, _| on.call([width]));
    }
    if let Some(on) = props.handler("onReset") {
        handle = handle.on_reset(move |_, _| on.call(()));
    }
    handle.into_any_element()
}
