//! `screens/ComingNext`: the roadmap.

use althar_kit_screens::ComingNext;
use gpui_kit::{AnyElement, App, IntoElement as _, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/screens/ComingNext/ComingNext.tsx",
        "ComingNext",
        coming_next,
    );
}

fn coming_next(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let items = props.get("items").unwrap_or_default();
    ComingNext::new(props.id(), items, props.text("suggest"), props.text("talk")).into_any_element()
}
