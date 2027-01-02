//! `thread/TablePanel`: `<TablePanel path table? more? onMore? error? source? way? defaultWay? onWayChange? onClose
//! onOpen? />`.

use althar_kit_thread::table_panel::{TablePanel, TablePanelProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/TablePanel/TablePanel.tsx",
        "TablePanel",
        table_panel,
    );
}

fn table_panel(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let close = props.handler("onClose");
    let mut panel = TablePanel::new(props.id(), props.de::<TablePanelProps>(), move |_, _| {
        if let Some(close) = &close {
            close.call(())
        }
    });
    if let Some(open) = props.handler("onOpen") {
        panel = panel.on_open(move |_, _| open.call(()));
    }
    if let Some(way) = props.handler("onWayChange") {
        panel = panel.on_way_change(move |value, _, _| way.call(value.value()));
    }
    if let Some(more) = props.handler("onMore") {
        panel = panel.on_more(move |_, _| more.call(()));
    }
    panel.into_any_element()
}
