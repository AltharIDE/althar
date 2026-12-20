//! `chrome/RemoveProject`: `<RemoveProject project working worktrees busy? error? onRemove onClose>`.

use althar_kit_chrome::remove_project::{RemoveProject, RemoveProjectProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/RemoveProject/RemoveProject.tsx",
        "RemoveProject",
        remove_project,
    );
}

fn remove_project(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut sheet = RemoveProject::new(props.id(), props.de::<RemoveProjectProps>());
    if let Some(on) = props.handler("onRemove") {
        sheet = sheet.on_remove(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        sheet = sheet.on_close(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
