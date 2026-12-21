//! `primitives/Segmented`: `<Segmented label? options value onChange>`.

use althar_kit::primitives::{Segmented, SegmentedProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/primitives/Segmented/Segmented.tsx",
        "Segmented",
        segmented,
    );
}

fn segmented(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut given = props.de::<SegmentedProps>();
    // Kept by the story's own component where it holds the choice.
    let held = props.held("value", "onChange", window, cx);
    if let Some(value) = held.as_ref().and_then(|held| held.read(cx).clone()) {
        given.value = Some(value);
    }
    let mut segmented = Segmented::new(props.id(), given.options, given.value);
    if let Some(label) = given.label {
        segmented = segmented.label(label);
    }
    if let Some(on) = props.handler("onChange") {
        segmented = segmented.on_change(move |value, window, cx| {
            on.call([value.to_string()]);
            if let Some(held) = &held {
                held.update(cx, |held, _| *held = Some(value.clone()));
                window.refresh();
            }
        });
    }
    segmented.into_any_element()
}
