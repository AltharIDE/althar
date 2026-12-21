//! `thread/Graph`: `<GraphChanged rev summary nodes ops cause project settled? undoFor? onUndo? />`,
//! `<GraphProposal by what nodes needs budget answer? defaultAnswer? onAnswer? onUndo? />` and
//! `<GraphStrip nodes />`.

use althar_kit::{
    css::El,
    foundations::vocabulary::{AllowedBy, GraphAnswer},
    primitives::ModelInfo,
};
use althar_kit_thread::{
    graph::{GraphCause, GraphChanged, GraphNode, GraphProposal, GraphStrip},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/thread/Graph/Graph.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "GraphChanged", |props, window, cx| {
        changed(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "GraphProposal", |props, window, cx| {
        proposal(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "GraphStrip", |props, window, cx| {
        strip(props, window, cx).into_any_element()
    });
}

#[derive(serde::Deserialize)]
#[serde(default)]
struct Cause {
    by: AllowedBy,
    lead: Option<ModelInfo>,
    why: String,
    rule: String,
}

impl Default for Cause {
    fn default() -> Cause {
        Cause {
            by: AllowedBy::Lead,
            lead: None,
            why: String::new(),
            rule: String::new(),
        }
    }
}

fn nodes(props: &Props) -> Vec<GraphNode> {
    props.get::<Vec<GraphNode>>("nodes").unwrap_or_default()
}

pub fn changed(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let cause = props.get::<Cause>("cause").unwrap_or_default();
    let cause = GraphCause::of(cause.by, cause.lead, &cause.why, &cause.rule);
    let mut line = GraphChanged::new(
        props.id(),
        props.f32("rev").unwrap_or_default() as u32,
        props.text("summary"),
        nodes(props),
        props
            .get::<Vec<SharedString>>("ops")
            .unwrap_or_default(),
        cause,
        props.text("project"),
    )
    .settled(props.bool("settled"))
    .default_open(props.bool("defaultOpen"));
    if let Some(seconds) = props.f32("undoFor") {
        line = line.undo_for(seconds as u32);
    }
    if let Some(undo) = props.handler("onUndo") {
        line = line.on_undo(move |_, _| undo.call(()));
    }
    line.into_el(window, cx)
}

pub fn proposal(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut ask = GraphProposal::new(
        props.id(),
        props.get::<ModelInfo>("by").unwrap_or_default(),
        props.text("what"),
        nodes(props),
        props.text("needs"),
        props.text("budget"),
    )
    .default_answer(props.get::<GraphAnswer>("defaultAnswer"));
    if props.get::<serde_json::Value>("answer").is_some() {
        ask = ask.answer(props.get::<GraphAnswer>("answer"));
    }
    if let Some(on) = props.handler("onAnswer") {
        ask = ask.on_answer(move |answer, _, _| on.call(answer.as_str()));
    }
    if let Some(on) = props.handler("onUndo") {
        ask = ask.on_undo(move |answer, _, _| on.call(answer.as_str()));
    }
    ask.into_el(window, cx)
}

pub fn strip(props: &Props, window: &mut Window, cx: &mut App) -> El {
    GraphStrip::new(props.id(), nodes(props)).into_el(window, cx)
}
