//! `thread/Tool`: `<Tool kind verb target meta? exit? state? why? answeredFrom? took? copy? sheet? defaultOpen?
//! onOpenTarget?>{output}</Tool>` and `<ToolGroup summary took? defaultOpen?>{calls}</ToolGroup>`.

use althar_kit::{
    css::El,
    foundations::vocabulary::{ToolKind, ToolState},
};
use althar_kit_thread::{
    part::IntoEl as _,
    tool::{Tool, ToolGroup},
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::held;
use crate::tree::{Props, Registry};

const TOOL: &str = "src/thread/Tool/Tool.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(TOOL, "Tool", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(TOOL, "ToolGroup", |props, window, cx| {
        group(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut tool = Tool::new(
        props.id(),
        props.get::<ToolKind>("kind").unwrap_or(ToolKind::Other),
        props.text("verb"),
        props.text("target"),
    )
    .state(props.get::<ToolState>("state").unwrap_or(ToolState::Done))
    .sheet(props.bool("sheet"))
    .default_open(props.bool("defaultOpen"));
    match (props.str("meta"), props.nodes("meta").pop()) {
        (Some(meta), _) => tool = tool.meta(meta.to_owned()),
        (None, Some(node)) => {
            let says = super::flow::says(&node);
            tool = tool.meta_element(node, says);
        }
        (None, None) => {}
    }
    if let Some(exit) = props.get::<f64>("exit") {
        tool = tool.exit(exit);
    }
    if let Some(why) = props.str("why") {
        tool = tool.why(why.to_owned());
    }
    if let Some(from) = props.str("answeredFrom") {
        tool = tool.answered_from(from.to_owned());
    }
    if let Some(took) = props.str("took") {
        tool = tool.took(took.to_owned());
    }
    if let Some(copy) = props.str("copy") {
        tool = tool.copy(copy.to_owned());
    }
    for output in props.children() {
        tool = tool.output(output);
    }
    if let Some(open) = props.handler("onOpenTarget") {
        tool = tool.on_open_target(move |_, _| open.call(()));
    }
    tool.into_el(window, cx)
}

pub fn group(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut group = ToolGroup::new(props.id(), props.text("summary"))
        .default_open(props.bool("defaultOpen"))
        .held(held(props.nodes("children"), window, cx));
    if let Some(took) = props.str("took") {
        group = group.took(took.to_owned());
    }
    group.into_el(window, cx)
}
