//! `primitives/LiveDot`: `<LiveDot ping? urgent? pulse? signal? />`.

use althar_kit::primitives::{LiveDot, LiveDotProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/LiveDot/LiveDot.tsx", "LiveDot");
    registry.component("src/primitives/LiveDot/LiveDot.tsx", "LiveDot", live_dot);
}

fn live_dot(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    LiveDot::new(props.id())
        .props(props.de::<LiveDotProps>())
        .into_any_element()
}
