//! `composer/ContextRing`: `<ContextRing used total model? note? usage? defaultOpen? onCompact? onClear? />`.

use althar_kit_composer::context_ring::{ContextRing, ContextRingProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/ContextRing/ContextRing.tsx",
        "ContextRing",
        context_ring,
    );
}

pub fn context_ring(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let de = props.de::<ContextRingProps>();
    let mut ring = ContextRing::new(props.id(), de.used, de.total).props(de);
    if let Some(note) = props.node("note") {
        ring = ring.note(note);
    }
    if let Some(on) = props.handler("onOpenChange") {
        ring = ring.on_open_change(move |open, _, _| on.call([open]));
    }
    if let Some(on) = props.handler("onCompact") {
        ring = ring.on_compact(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClear") {
        ring = ring.on_clear(move |_, _| on.call(()));
    }
    ring.into_any_element()
}
