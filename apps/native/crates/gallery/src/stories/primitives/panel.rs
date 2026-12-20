//! `primitives/Panel`: `<Panel as? kicker? title lede? foot? headingLevel?>{rows}</Panel>`.

use althar_kit::primitives::{HeadingLevel, Panel};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/primitives/Panel/Panel.tsx", "Panel", panel);
}

fn panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut panel = Panel::new(props.id(), props.text("title"))
        .form(props.str("as") == Some("form"))
        .foot(
            props
                .nodes("foot")
                .into_iter()
                .map(IntoElement::into_any_element),
        )
        .children(props.children());
    let kicker = props.text("kicker");
    if !kicker.is_empty() {
        panel = panel.kicker(kicker);
    }
    let lede = props.text("lede");
    if !lede.is_empty() {
        panel = panel.lede(lede);
    }
    let level = match props.f32("headingLevel").map(|level| level as u8) {
        Some(1) => Some(HeadingLevel::H1),
        Some(3) => Some(HeadingLevel::H3),
        Some(4) => Some(HeadingLevel::H4),
        Some(5) => Some(HeadingLevel::H5),
        Some(6) => Some(HeadingLevel::H6),
        _ => None,
    };
    if let Some(level) = level {
        panel = panel.heading_level(level);
    }
    panel.into_any_element()
}
