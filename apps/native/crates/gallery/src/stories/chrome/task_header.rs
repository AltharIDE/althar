//! `chrome/TaskHeader`: `<TaskHeader title status state? why? steps? took? elapsed? faces? face? onFace? waits? beside?
//! parts? actions? />`.

use althar_kit_chrome::task_header::{HeaderWaits, TaskHeader, TaskHeaderProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::task_waits::{waited_by, waits_for};
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/TaskHeader/TaskHeader.tsx",
        "TaskHeader",
        task_header,
    );
}

fn task_header(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut header = TaskHeader::new(
        props.id(),
        props.text("title"),
        althar_kit::foundations::TaskStatus::Running,
    )
    .props(props.de::<TaskHeaderProps>());
    if let Some(waits) = props.at("waits") {
        let start = waits.handler("onStartNow");
        header = header.waits(HeaderWaits {
            waits_for: waits_for(&waits),
            waited_by: waited_by(&waits),
            on_start_now: start.map(|on| {
                std::rc::Rc::new(move |_: &mut Window, _: &mut App| on.call(()))
                    as althar_kit_chrome::OnPress
            }),
        });
    }
    if let Some(on) = props.handler("onFace") {
        header = header.on_face(move |face, _, _| on.call([face.to_string()]));
    }
    if let Some(beside) = props.node("beside") {
        header = header.beside(beside);
    }
    if let Some(parts) = props.node("parts") {
        header = header.parts(parts);
    }
    for action in props.nodes("actions") {
        header = header.action(action);
    }
    header.into_any_element()
}
