//! `thread/StepGraph`: `<StepGraph lanes rounds steps detail? open? onOpenChange? onRound? text?>`.
//!
//! `detail` is a function of the web's story that makes a step's report; its result isn't in the data, so a card's
//! popover has no content here (it only shows once opened, which a static capture doesn't do).

use std::rc::Rc;

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    step_graph::{StepGraph, StepGraphLane, StepGraphRound, StepGraphStep},
};
use gpui_kit::{App, IntoElement, ParentElement as _, SharedString, Window, div};

use crate::tree::{Props, Registry};

const STEP_GRAPH: &str = "src/thread/StepGraph/StepGraph.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(STEP_GRAPH, "StepGraph", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut graph = StepGraph::new(
        props.id(),
        props.get::<Vec<StepGraphLane>>("lanes").unwrap_or_default(),
        props
            .get::<Vec<StepGraphRound>>("rounds")
            .unwrap_or_default(),
        props.get::<Vec<StepGraphStep>>("steps").unwrap_or_default(),
    );
    if props.function("detail").is_some() {
        graph = graph.detail(Rc::new(|_, _, _| div().into_any_element()));
    }
    if let Some(open) = props.raw("open") {
        graph = graph.open(
            props
                .get::<Option<SharedString>>("open")
                .flatten()
                .filter(|_| !matches!(open, crate::data::Value::Null)),
        );
    }
    if let Some(on) = props.handler("onOpenChange") {
        graph = graph.on_open_change(move |id, _, _| on.call(id.map(|id| id.to_string())));
    }
    if let Some(on) = props.handler("onRound") {
        graph = graph.on_round(move |id, _, _| on.call(id.to_string()));
    }
    graph.into_el(window, cx)
}
