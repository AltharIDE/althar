//! `primitives/NextStep`: `<NextSteps>{steps}</NextSteps>` and `<NextStep onPress? label? busy? disabled? doing? signal?
//! arrow?>{words}</NextStep>`.

use althar_kit::primitives::{NextStep, NextSteps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/primitives/NextStep/NextStep.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "NextSteps", next_steps);
    registry.component(MODULE, "NextStep", next_step);
}

fn next_steps(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    NextSteps::new()
        .children(props.children())
        .into_any_element()
}

fn next_step(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut step = NextStep::new(props.id(), props.text("children"))
        .busy(props.bool("busy"))
        .disabled(props.bool("disabled"))
        .signal(props.bool("signal"))
        .arrow(props.bool("arrow"));
    if let Some(label) = props.str("label") {
        step = step.label(label.to_owned());
    }
    if props.raw("doing").is_some() {
        step = step.doing(props.text("doing"));
    }
    if let Some(on_press) = props.handler("onPress") {
        step = step.on_press(move |_, _| on_press.call(()));
    }
    step.into_any_element()
}
