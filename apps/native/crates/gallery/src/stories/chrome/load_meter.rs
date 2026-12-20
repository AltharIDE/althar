//! `chrome/LoadMeter`: `<LoadMeter load agents? workers? slots? defaultOpen? onOpen? onWorker? onHide?>`, and its peek,
//! `<LoadPeek load agents? workers? slots? onOpen? onWorker? onHide?>`.

use althar_kit_chrome::load_meter::{LoadMeter, LoadMeterProps, LoadPeek, LoadPeekProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/chrome/LoadMeter/LoadMeter.tsx", "LoadMeter");
    registry.component(
        "src/chrome/LoadMeter/LoadMeter.tsx",
        "LoadMeter",
        load_meter,
    );
    registry.component("src/chrome/LoadMeter/LoadPeek.tsx", "LoadPeek", load_peek);
}

pub(super) fn load_meter(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut meter = LoadMeter::from_props(props.id(), props.de::<LoadMeterProps>());
    if let Some(on) = props.handler("onOpen") {
        meter = meter.on_open(move |id, _, _| on.call(id));
    }
    if let Some(on) = props.handler("onWorker") {
        meter = meter.on_worker(move |id, _, _| on.call(id));
    }
    if let Some(on) = props.handler("onHide") {
        meter = meter.on_hide(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenChange") {
        meter = meter.on_open_change(move |open, _, _| on.call(open));
    }
    meter.into_any_element()
}

fn load_peek(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut peek = LoadPeek::from_props(props.id(), props.de::<LoadPeekProps>());
    if let Some(on) = props.handler("onOpen") {
        peek = peek.on_open(move |id, _, _| on.call(id));
    }
    if let Some(on) = props.handler("onWorker") {
        peek = peek.on_worker(move |id, _, _| on.call(id));
    }
    if let Some(on) = props.handler("onHide") {
        peek = peek.on_hide(move |_, _| on.call(()));
    }
    peek.into_any_element()
}
