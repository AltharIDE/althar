//! `thread/SystemLine`: `<SystemLine words now? said? defaultOpen?>{children}</SystemLine>`, and what it opens to:
//! `<SystemLineDetail>`, `<SystemLineRows>` of `<SystemLineRow words when? data-item?>{children}</SystemLineRow>`.

use althar_kit::css::El;
use althar_kit_thread::{
    part::{Held, IntoEl as _},
    system_line::{SystemLine, SystemLineDetail, SystemLineRow, SystemLineRows},
};
use gpui_kit::{App, IntoElement, Window};
use serde::Deserialize;

use super::flow::{pieces, put};
use crate::tree::{Node, Props, Registry};

const SYSTEM_LINE: &str = "src/thread/SystemLine/SystemLine.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(SYSTEM_LINE, "SystemLine", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(SYSTEM_LINE, "SystemLineDetail", |props, window, cx| {
        detail(props, window, cx).into_any_element()
    });
    registry.component(SYSTEM_LINE, "SystemLineRows", |props, window, cx| {
        rows(props, window, cx).into_any_element()
    });
    registry.component(SYSTEM_LINE, "SystemLineRow", |props, window, cx| {
        row(props, window, cx).into_any_element()
    });
}

/// What the line opens to: the parts of it as elements of the kit's CSS, anything else as it is drawn.
fn opens_to(nodes: Vec<Node>, window: &mut Window, cx: &mut App) -> Vec<Held> {
    nodes
        .into_iter()
        .map(|node| {
            let part: Option<fn(&Props, &mut Window, &mut App) -> El> = match (
                node.is(SYSTEM_LINE, "SystemLineDetail"),
                node.is(SYSTEM_LINE, "SystemLineRows"),
            ) {
                (true, _) => Some(detail),
                (_, true) => Some(rows),
                _ => None,
            };
            match (part, node.props()) {
                (Some(part), Some(props)) => Held::El(part(&props, window, cx)),
                _ => Held::Any(IntoElement::into_any_element(node)),
            }
        })
        .collect()
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut line = SystemLine::new(props.id(), props.text("words"))
        .now(props.str("now").map(str::to_owned))
        .default_open(props.bool("defaultOpen"));
    let said = props.nodes("said");
    if !said.is_empty() {
        let made = pieces(said, window, cx);
        line = line.said(move |span| put(span, made));
    }
    let children = props.nodes("children");
    if !children.is_empty() {
        line = line.held(opens_to(children, window, cx));
    }
    line.into_el(window, cx)
}

pub fn detail(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let nodes = props.nodes("children");
    let made = pieces(nodes, window, cx);
    SystemLineDetail::new(move |detail| put(detail, made)).into_el(window, cx)
}

pub fn rows(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let rows: Vec<SystemLineRow> = props
        .nodes("children")
        .into_iter()
        .filter_map(|node| node.props().map(|props| row_of(&props, window, cx)))
        .collect();
    SystemLineRows::new(props.id(), rows).into_el(window, cx)
}

#[derive(Deserialize)]
struct When {
    at: String,
    iso: String,
}

fn row_of(props: &Props, window: &mut Window, cx: &mut App) -> SystemLineRow {
    let mut row = SystemLineRow::new(props.id(), props.text("words"))
        .item(props.str("data-item").map(str::to_owned));
    if let Some(when) = props.get::<When>("when") {
        row = row.when(when.at, when.iso);
    }
    let nodes = props.nodes("children");
    if !nodes.is_empty() {
        let made = pieces(nodes, window, cx);
        row = row.children(move |body| put(body, made));
    }
    row
}

pub fn row(props: &Props, window: &mut Window, cx: &mut App) -> El {
    row_of(props, window, cx).into_el(window, cx)
}
