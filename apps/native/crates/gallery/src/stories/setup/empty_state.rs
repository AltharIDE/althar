//! `setup/EmptyState`: a section's mark, what will be here, how it gets here, and what to press.

use althar_kit::primitives::HeadingLevel;
use althar_kit_setup::{EmptyState, EmptyStateVariant};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/EmptyState/EmptyState.tsx",
        "EmptyState",
        empty_state,
    );
}

fn empty_state(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut empty = EmptyState::new(props.id(), props.text("title"), props.text("line"));
    if let Some(icon) = props.get("icon") {
        empty = empty.icon(icon);
    }
    if let Some(mark) = props.node("mark") {
        empty = empty.mark(mark);
    }
    empty = empty.actions(
        props
            .nodes("actions")
            .into_iter()
            .map(IntoElement::into_any_element),
    );
    if let Some(variant) = props.get::<EmptyStateVariant>("variant") {
        empty = empty.variant(variant);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        empty = empty.heading_level(match level {
            1 => HeadingLevel::H1,
            2 => HeadingLevel::H2,
            3 => HeadingLevel::H3,
            4 => HeadingLevel::H4,
            5 => HeadingLevel::H5,
            _ => HeadingLevel::H6,
        });
    }
    empty.into_any_element()
}
