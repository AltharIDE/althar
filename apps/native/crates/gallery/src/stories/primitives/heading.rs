//! `primitives/Heading`: `<Heading level={1…6}>{words}</Heading>`.

use althar_kit::primitives::{Heading, HeadingLevel};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Heading/Heading.tsx", "Heading", heading);
}

fn heading(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let level = match props.get::<u8>("level") {
        Some(1) => HeadingLevel::H1,
        Some(3) => HeadingLevel::H3,
        Some(4) => HeadingLevel::H4,
        Some(5) => HeadingLevel::H5,
        Some(6) => HeadingLevel::H6,
        _ => HeadingLevel::H2,
    };
    Heading::new(props.id(), level, props.text("children")).into_any_element()
}
