//! `thread/Canvas/ArtifactDrawing`: `<ArtifactDrawing scale title? still? />`.

use althar_kit_thread::artifact_drawing::{ArtifactDrawing, ArtifactDrawingProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/Canvas/ArtifactDrawing.tsx",
        "ArtifactDrawing",
        artifact_drawing,
    );
}

fn artifact_drawing(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let read = props.de::<ArtifactDrawingProps>();
    ArtifactDrawing::new(props.id(), read.scale)
        .props(read)
        .into_any_element()
}
