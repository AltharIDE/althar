//! `home/ProjectList`: `<ProjectList projects onOpenProject? onNewProject? onTalk? onProjectSettings?
//! onRemoveProject? />`.

use althar_kit_home::{ProjectList, ProjectListProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/home/ProjectList/ProjectList.tsx",
        "ProjectList",
        project_list,
    );
}

fn project_list(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut list = ProjectList::new(props.id(), props.de::<ProjectListProps>());
    if let Some(on) = props.handler("onOpenProject") {
        list = list.on_open_project(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onNewProject") {
        list = list.on_new_project(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTalk") {
        list = list.on_talk(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onProjectSettings") {
        list = list.on_project_settings(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onRemoveProject") {
        list = list.on_remove_project(move |id, _, _| on.call(id.to_string()));
    }
    list.into_any_element()
}
