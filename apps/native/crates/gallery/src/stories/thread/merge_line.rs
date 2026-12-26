//! `thread/MergeLine`: `<MergeLine rows branch? label? />`.

use althar_kit_thread::merge_line::{MergeLine, MergeLineProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/MergeLine/MergeLine.tsx",
        "MergeLine",
        merge_line,
    );
}

fn merge_line(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    MergeLine::new(props.id(), props.de::<MergeLineProps>()).into_any_element()
}
