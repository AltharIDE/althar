//! `thread/DocPanel`: `<DocPanel doc onClose onOpen? loading? error? file? change? />`.

use althar_kit_thread::doc_panel::{DocPanel, DocPanelProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/DocPanel/DocPanel.tsx", "DocPanel", doc_panel);
}

fn doc_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let close = props.handler("onClose");
    let mut panel = DocPanel::new(props.id(), props.de::<DocPanelProps>(), move |_, _| {
        if let Some(close) = &close {
            close.call(())
        }
    });
    if let Some(open) = props.handler("onOpen") {
        panel = panel.on_open(move |_, _| open.call(()));
    }
    panel.into_any_element()
}
