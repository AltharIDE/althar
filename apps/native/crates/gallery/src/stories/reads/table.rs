//! `thread/Table`: `<Table head rows caption? rowHeaders? align? wrap? flat? widths? fit? fill? />`.

use althar_kit_reads::table::{Cell, Table, TableProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/thread/Table/Table.tsx", "Table", table);
}

fn table(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let head: Vec<SharedString> = props.get("head").unwrap_or_default();
    let rows: Vec<Vec<SharedString>> = props.get("rows").unwrap_or_default();
    Table::new(
        props.id(),
        head.into_iter().map(Cell::from).collect(),
        rows.into_iter()
            .map(|row| row.into_iter().map(Cell::from).collect())
            .collect(),
    )
    .props(props.de::<TableProps>())
    .into_any_element()
}
