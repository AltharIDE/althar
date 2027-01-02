//! `primitives/CountdownRing`: `<CountdownRing left />`.

use althar_kit::primitives::CountdownRing;
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline(
        "src/primitives/CountdownRing/CountdownRing.tsx",
        "CountdownRing",
    );
    registry.component(
        "src/primitives/CountdownRing/CountdownRing.tsx",
        "CountdownRing",
        countdown_ring,
    );
}

fn countdown_ring(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    CountdownRing::new(props.id(), props.f32("left").unwrap_or(1.)).into_any_element()
}
