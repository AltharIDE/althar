//! `home/EdgeSheet`: `<EdgeSheet waiting needs? work tone? onOpenApp? failure? />`, and its stories' sheets.

use althar_kit_home::{EdgeSheet, EdgeSheetProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/home/EdgeSheet/EdgeSheet.tsx", "EdgeSheet", edge_sheet);
    registry.class(
        "src/home/EdgeSheet/EdgeSheet.stories.module.css#paper",
        "width: 360px; max-width: 100%; border-radius: 12px; background: var(--n-1); \
         box-shadow: 0 0 0 0.5px rgba(20, 20, 28, 0.2), var(--lift-dialog)",
    );
    registry.class(
        "src/home/EdgeSheet/EdgeSheet.stories.module.css#ink",
        "width: 360px; max-width: 100%; border-radius: 0 0 22px 22px; background: #000",
    );
}

fn edge_sheet(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut sheet = props.placed(EdgeSheet::new(props.id(), props.de::<EdgeSheetProps>()));
    let needs = props.nodes("needs");
    if !needs.is_empty() {
        sheet = sheet.needs(needs.into_iter().map(IntoElement::into_any_element));
    }
    if let Some(failure) = props.node("failure") {
        sheet = sheet.failure(failure);
    }
    if let Some(on) = props.handler("onOpenApp") {
        sheet = sheet.on_open_app(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
