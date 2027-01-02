//! `primitives/TaskGlyph`: `<TaskGlyph status />`.

use althar_kit::{foundations::TaskStatus, primitives::TaskGlyph};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.inline("src/primitives/TaskGlyph/TaskGlyph.tsx", "TaskGlyph");
    registry.component(
        "src/primitives/TaskGlyph/TaskGlyph.tsx",
        "TaskGlyph",
        task_glyph,
    );
}

fn task_glyph(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let status = props
        .get::<TaskStatus>("status")
        .unwrap_or(TaskStatus::Running);
    TaskGlyph::new(props.id(), status).into_any_element()
}
