//! `composer/Behind`: `<Behind wait? processes? sources? heard? arrivalFor? onStop? onDismiss? onOutput? onOpenUrl?
//! onStopHeld? onFront? onStartAnyway? onStopListening? open? defaultOpen? onOpenChange? />`.

use althar_kit_composer::behind::{Behind, BehindProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/composer/Behind/Behind.tsx", "Behind", behind);
}

pub fn behind(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut behind = Behind::new(props.id(), props.de::<BehindProps>());
    if let Some(on) = props.handler("onStopHeld") {
        behind = behind.on_stop_held(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onFront") {
        behind = behind.on_front(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onStartAnyway") {
        behind = behind.on_start_anyway(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onStop") {
        behind = behind.on_stop(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onDismiss") {
        behind = behind.on_dismiss(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onOutput") {
        behind = behind.on_output(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onOpenUrl") {
        behind = behind.on_open_url(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onStopListening") {
        behind = behind.on_stop_listening(move |id, _, _| on.call([id]));
    }
    if let Some(on) = props.handler("onOpenChange") {
        behind = behind.on_open_change(move |open, _, _| on.call([open]));
    }
    behind.into_any_element()
}
