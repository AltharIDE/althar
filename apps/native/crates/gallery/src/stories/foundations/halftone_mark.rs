//! `foundations/HalftoneMark`: `<HalftoneMark size? rise? />`.

use althar_kit::foundations::{HalftoneMark, HalftoneMarkProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/foundations/HalftoneMark/HalftoneMark.tsx",
        "HalftoneMark",
        halftone_mark,
    );
}

fn halftone_mark(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    HalftoneMark::from_props(props.id(), props.de::<HalftoneMarkProps>()).into_any_element()
}
