//! `board/NextRow`: `<NextRow place task kind? continues? title wait reason current? foot? onOpen? onStart? onHold?
//! menu? />`.

use althar_kit_board::{NextRow, NextRowProps, board_list};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Window, div};

use crate::{
    data::Value,
    tree::{Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component("src/board/NextRow/NextRow.tsx", "NextRow", next_row);
    registry.component("src/board/Board/Board.tsx", "BoardList", list);
}

/// `<BoardList>{rows}</BoardList>`.
fn list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    // `Children.map` makes one item of a fragment given whole, and of the story a decorator puts in it, however many
    // rows that draws.
    let fragment = matches!(
        props.raw("children"),
        Some(Value::Element(element)) if &*element.name == "Fragment"
    ) || matches!(props.raw("children"), Some(Value::Story(_)));
    let rows = props.children();
    match fragment {
        true => board_list(&props.id(), [div().children(rows).into_any_element()]),
        false => board_list(&props.id(), rows),
    }
    .into_any_element()
}

fn next_row(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut row = props.placed(NextRow::new(props.id(), props.de::<NextRowProps>()));
    // A window that names no task: the story's `text.task` gives nothing back.
    if props
        .at("text")
        .and_then(|text| text.function("task"))
        .is_some()
    {
        row = row.task_words(|_| String::new());
    }
    if let Some(foot) = props.node("foot") {
        row = row.foot(foot);
    }
    if let Some(menu) = props.node("menu") {
        row = row.menu(menu);
    }
    if let Some(on) = props.handler("onOpen") {
        row = row.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onStart") {
        row = row.on_start(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onHold") {
        row = row.on_hold(move |_, _| on.call(()));
    }
    row.into_any_element()
}
