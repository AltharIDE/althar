//! `thread/StartedTask`: `<StartedTask title tone word detail? model? onClick? />`.

use althar_kit::{css::El, primitives::ModelInfo};
use althar_kit_thread::{
    part::IntoEl as _,
    started_task::{StartedTask, StartedTone},
};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/StartedTask/StartedTask.tsx",
        "StartedTask",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let tone = props
        .str("tone")
        .and_then(StartedTone::of)
        .unwrap_or(StartedTone::Status(
            althar_kit::foundations::TaskStatus::Running,
        ));
    let click = props.handler("onClick");
    StartedTask::new(props.id(), props.text("title"), tone, props.text("word"))
        .detail(props.str("detail").map(str::to_owned))
        .model(props.get::<ModelInfo>("model"))
        .on_click(move |_, _| {
            if let Some(click) = &click {
                click.call(());
            }
        })
        .into_el(window, cx)
}
