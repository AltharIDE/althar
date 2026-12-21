//! `chrome/ProjectSwitcher`: `<ProjectSwitcher current projects onPick onRename? onNew? open? defaultOpen? renaming? />`.

use althar_kit_chrome::project_switcher::{ProjectSwitcher, ProjectSwitcherProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/ProjectSwitcher/ProjectSwitcher.tsx",
        "ProjectSwitcher",
        project_switcher,
    );
    // `display: inline-flex` on the web.
    registry.inline(
        "src/chrome/ProjectSwitcher/ProjectSwitcher.tsx",
        "ProjectSwitcher",
    );
}

fn project_switcher(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut switcher = ProjectSwitcher::new(props.id(), props.de::<ProjectSwitcherProps>());
    if let Some(on) = props.handler("onPick") {
        switcher = switcher.on_pick(move |id, _, _| on.call(id));
    }
    if let Some(on) = props.handler("onRename") {
        switcher = switcher.on_rename(move |name, _, _| on.call(name));
    }
    if let Some(on) = props.handler("onNew") {
        switcher = switcher.on_new(move |_, _| on.call(()));
    }
    switcher.into_any_element()
}
