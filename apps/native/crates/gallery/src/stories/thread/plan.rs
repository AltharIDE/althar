//! `thread/Plan`: `<Plan steps updated?>`.

use althar_kit::css::El;
use althar_kit_thread::{
    part::IntoEl as _,
    plan::{Plan, PlanStep},
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const PLAN: &str = "src/thread/Plan/Plan.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(PLAN, "Plan", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut plan = Plan::new(
        props.id(),
        props.get::<Vec<PlanStep>>("steps").unwrap_or_default(),
    );
    if let Some(updated) = props.str("updated") {
        plan = plan.updated(updated.to_owned());
    }
    plan.into_el(window, cx)
}
