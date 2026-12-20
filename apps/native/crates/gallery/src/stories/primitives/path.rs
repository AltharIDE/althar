//! `primitives/Path`: `<Path path dirClassName? nameClassName? hover? />`.

use althar_kit::primitives::Path;
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Path/Path.tsx", "Path", path);
}

fn path(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Path::new(props.id(), props.text("path")).into_any_element()
}
