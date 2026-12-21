//! `composer/Goal`: `<Goal goal objectiveLimit expanded onExpand onPause? onResume? onEdit? onClear? />`.

use althar_kit_composer::goal::{Goal, GoalProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component("src/composer/Goal/Goal.tsx", "Goal", goal);
}

pub fn goal(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut goal = Goal::new(props.id(), props.de::<GoalProps>());
    if let Some(on) = props.handler("onExpand") {
        goal = goal.on_expand(move |expanded, _, _| on.call([expanded]));
    }
    if let Some(on) = props.handler("onPause") {
        goal = goal.on_pause(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onResume") {
        goal = goal.on_resume(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onEdit") {
        goal = goal.on_edit(move |objective, _, _| on.call([objective.to_string()]));
    }
    if let Some(on) = props.handler("onClear") {
        goal = goal.on_clear(move |_, _| on.call(()));
    }
    goal.into_any_element()
}
