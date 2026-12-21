//! `setup/TaskFolderPlace`: `<TaskFolderPlace crumbs path defaultPath inUse from problem free earlier onChoose
//! onDefault onShow error? />`.

use althar_kit_setup::task_folder_place::{TaskFolderPlace, TaskFolderPlaceProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/TaskFolderPlace/TaskFolderPlace.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "TaskFolderPlace", task_folder_place);
}

fn task_folder_place(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut place = TaskFolderPlace::new(props.id(), props.de::<TaskFolderPlaceProps>());
    if let Some(on) = props.handler("onChoose") {
        place = place.on_choose(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDefault") {
        place = place.on_default(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onShow") {
        place = place.on_show(move |_, _| on.call(()));
    }
    place.into_any_element()
}
