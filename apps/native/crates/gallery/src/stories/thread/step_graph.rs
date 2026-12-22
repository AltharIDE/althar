//! `thread/StepGraph`: `<StepGraph lanes rounds steps detail? open? onOpenChange? onRound? text?>`.
//!
//! `detail` is a function of the web's story that makes a step's report; its result isn't in the data, so it is written
//! again here (`report`).

use std::rc::Rc;

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    step_graph::{StepGraph, StepGraphLane, StepGraphRound, StepGraphStep},
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

const STEP_GRAPH: &str = "src/thread/StepGraph/StepGraph.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(STEP_GRAPH, "StepGraph", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

/// `report`: a step's, in a paragraph with no margin.
fn report(id: &str, _: &mut Window, _: &mut App) -> AnyElement {
    El::new()
        .tag("p")
        .style("margin", "0")
        .text(format!(
            "The report of {id}: what it found, what it did, and its summary."
        ))
        .into_any_element()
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
        graph = graph.detail(Rc::new(report));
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
