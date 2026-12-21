//! `thread/TaskFace`: `<TaskFace composer panel? panelWidth? unseen? under?>{thread}</TaskFace>`, and the shell a
//! story gives its thread (`ThreadShellProvider`).

use std::rc::Rc;

use althar_kit::css::El;
use althar_kit_reads::shell::{ThreadShell, ThreadShellProvider};
use althar_kit_thread::{part::IntoEl as _, task_face::TaskFace};
use gpui_kit::{App, IntoElement, ParentElement as _, Window, div};

use super::flow::held;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/TaskFace/TaskFace.tsx",
        "TaskFace",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
    registry.component(
        "src/thread/Shell/Shell.tsx",
        "ThreadShellProvider",
        |props, _, _| {
            // The services a story's `value` names, each recording its call.
            let mut shell = ThreadShell::default();
            if let Some(value) = props.at("value") {
                if let Some(open) = value.handler("openImage") {
                    shell.open_image = Some(Rc::new(move |image, _, _, _| {
                        open.call(image.name.to_string())
                    }));
                }
                if let Some(open) = value.handler("openDoc") {
                    shell.open_doc = Some(Rc::new(move |_, _, _| open.call(())));
                }
                if let Some(open) = value.handler("openStep") {
                    shell.open_step =
                        Some(Rc::new(move |step, _, _| open.call(step.id.to_string())));
                }
            }
            ThreadShellProvider::new(shell, div().children(props.children())).into_any_element()
        },
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut face = TaskFace::new(props.id())
        .under(props.bool("under"))
        .held(held(props.nodes("children"), window, cx));
    if let Some(composer) = props.node("composer") {
        face = face.composer(composer);
    }
    if let Some(panel) = props.node("panel") {
        face = face.panel(panel);
    }
    if let Some(width) = props.f32("panelWidth") {
        face = face.panel_width(width);
    }
    if let Some(unseen) = props.f32("unseen") {
        face = face.unseen(unseen as u32);
    }
    face.into_el(window, cx)
}
