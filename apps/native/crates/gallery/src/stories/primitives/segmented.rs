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

fn segmented(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let given = props.de::<SegmentedProps>();
    let mut segmented = Segmented::new(props.id(), given.options, given.value);
    if let Some(label) = given.label {
        segmented = segmented.label(label);
    }
    if let Some(on) = props.handler("onChange") {
        segmented = segmented.on_change(move |value, _, _| on.call([value.to_string()]));
    }
    segmented.into_any_element()
}
