//! `primitives/SidePanel`: `<SidePanel label head actions? onClose onBack?>{SidePanelBody}</SidePanel>`, with
//! `SidePanelBody` and `SidePanelTitle`.

use althar_kit::primitives::{HeadingLevel, SidePanel, SidePanelBody, SidePanelTitle};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

const PANEL: &str = "src/primitives/SidePanel/SidePanel.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(PANEL, "SidePanel", side_panel);
    registry.component(PANEL, "SidePanelBody", body);
    registry.component(PANEL, "SidePanelTitle", title);
}

fn side_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let on_close = props.handler("onClose");
    let mut panel = SidePanel::new(props.id(), props.text("label"), move |_, _| {
        if let Some(on) = &on_close {
            on.call(());
        }
    })
    .actions(
        props
            .nodes("actions")
            .into_iter()
            .map(IntoElement::into_any_element),
    );
    for head in props.nodes("head") {
        panel = panel.head(head);
    }
    if let Some(on) = props.handler("onBack") {
        panel = panel.on_back(move |_, _| on.call(()));
    }
    panel.children(props.children()).into_any_element()
}

fn body(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    SidePanelBody::new(props.id())
        .children(props.children())
        .into_any_element()
}

fn title(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let level = match props.f32("level").map(|level| level as usize) {
        Some(1) => HeadingLevel::H1,
        Some(3) => HeadingLevel::H3,
        Some(4) => HeadingLevel::H4,
        Some(5) => HeadingLevel::H5,
        Some(6) => HeadingLevel::H6,
        _ => HeadingLevel::H2,
    };
    SidePanelTitle::new(props.id(), props.text("children"))
        .level(level)
        .into_any_element()
}
