//! `thread/WorkLine`: `<WorkLine took live? summary? who?>{steps}</WorkLine>`, `<WorkSaid source>`, `<WorkNote>{words}`
//! and `<WorkShots shots>`.

use althar_kit::{css::El, primitives::ModelInfo};
use althar_kit_thread::{
    part::IntoEl as _,
    work_line::{WorkLine, WorkNote, WorkSaid, WorkShot, WorkShots},
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::held;
use crate::data::Value;
use crate::tree::{Props, Registry};

const WORK: &str = "src/thread/WorkLine/WorkLine.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(WORK, "WorkLine", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.component(WORK, "WorkSaid", |props, window, cx| {
        said_part(props, window, cx).into_any_element()
    });
    registry.component(WORK, "WorkNote", |props, window, cx| {
        note_part(props, window, cx).into_any_element()
    });
    registry.component(WORK, "WorkShots", |props, window, cx| {
        shots_part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut line = WorkLine::new(props.id(), props.text("took"))
        .live(props.bool("live"))
        .default_open(props.bool("defaultOpen"));
    if let Some(summary) = props.str("summary") {
        line = line.summary(summary.to_owned());
    }
    if let Some(who) = props.get::<ModelInfo>("who") {
        line = line.who(who);
    }
    if props.raw("children").is_some_and(|children| !matches!(children, Value::Null)) {
        line = line.held(held(props.nodes("children"), window, cx));
    }
    line.into_el(window, cx)
}

pub fn said_part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    WorkSaid::new(props.id(), props.text("source")).into_el(window, cx)
}

pub fn note_part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    WorkNote::new(props.text("children")).into_el(window, cx)
}

pub fn shots_part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let shots = props.get::<Vec<WorkShot>>("shots").unwrap_or_default();
    WorkShots::new(props.id(), shots).into_el(window, cx)
}
