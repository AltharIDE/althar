//! `thread/Step`: `<Step n of label model? state? why? outcome? took? detail? thread? defaultOpen?>` and
//! `<StepPosition n of state>`.

use althar_kit::{css::El, foundations::vocabulary::StepState, primitives::ModelInfo};
use althar_kit_reads::shell::StepRef;
use althar_kit_thread::{
    part::IntoEl as _,
    step::{Step, step_position},
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const STEP: &str = "src/thread/Step/Step.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(STEP, "Step", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.inline(STEP, "StepPosition");
    registry.component(STEP, "StepPosition", |props, _, _| {
        step_position(
            props.id(),
            props.f32("n").unwrap_or(1.) as usize,
            props.f32("of").unwrap_or(1.) as usize,
            props
                .get::<StepState>("state")
                .unwrap_or(StepState::Started),
        )
        .into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut step = Step::new(
        props.id(),
        props.f32("n").unwrap_or(1.) as usize,
        props.f32("of").unwrap_or(1.) as usize,
        props.text("label"),
    )
    .state(
        props
            .get::<StepState>("state")
            .unwrap_or(StepState::Started),
    )
    .default_open(props.bool("defaultOpen"));
    if let Some(model) = props.get::<ModelInfo>("model") {
        step = step.model(model);
    }
    if let Some(why) = props.str("why") {
        step = step.why(why.to_owned());
    }
    if let Some(outcome) = props.str("outcome") {
        step = step.outcome(outcome.to_owned());
    }
    if let Some(took) = props.str("took") {
        step = step.took(took.to_owned());
    }
    if let Some(detail) = props.node("detail") {
        step = step.detail(detail);
    }
    if let Some(thread) = props.get::<StepRef>("thread") {
        step = step.thread(thread);
    }
    step.into_el(window, cx)
}
