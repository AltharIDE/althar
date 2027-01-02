//! `primitives/Checks`: `<Checks checks />`.

use althar_kit::primitives::{ChangeCheck, Checks};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Checks/Checks.tsx", "Checks", checks);
}

fn checks(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Checks::new(
        props.id(),
        props.get::<Vec<ChangeCheck>>("checks").unwrap_or_default(),
    )
    .into_any_element()
}
