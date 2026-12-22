//! `coordinator/TaskCard`: `<TaskCard task title status steps at … meta? footNote? onOpen? />` and
//! `<TaskMark task verb detail? at steps step now last? onJump? />`.

use althar_kit_coordinator::{TaskCard, TaskCardProps, TaskMark, TaskMarkProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/coordinator/TaskCard/TaskCard.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "TaskCard", task_card);
    registry.component(MODULE, "TaskMark", task_mark);
}

fn task_card(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = TaskCard::new(props.id(), props.de::<TaskCardProps>());
    if let Some(meta) = props.node("meta") {
        card = card.meta(meta);
    }
    if let Some(note) = props.node("footNote") {
        card = card.foot_note(note);
    }
    if let Some(on) = props.handler("onOpen") {
        card = card.on_open(move |task, _, _| on.call(task.to_string()));
    }
    card.into_any_element()
}

fn task_mark(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut mark = TaskMark::new(props.id(), props.de::<TaskMarkProps>());
    if let Some(on) = props.handler("onJump") {
        mark = mark.on_jump(move |_, _| on.call(()));
    }
    mark.into_any_element()
}
