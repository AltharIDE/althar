//! `home/OtherWorkspaces`: `<OtherWorkspaces workspaces onOpen />`.

use althar_kit_home::{OtherWorkspace, OtherWorkspaces};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/home/OtherWorkspaces/OtherWorkspaces.tsx",
        "OtherWorkspaces",
        other_workspaces,
    );
}

fn other_workspaces(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let workspaces: Vec<OtherWorkspace> = props.get("workspaces").unwrap_or_default();
    let mut line = OtherWorkspaces::new(props.id(), workspaces);
    if let Some(on_open) = props.handler("onOpen") {
        line = line.on_open(move |id, _, _| on_open.call(id.to_string()));
    }
    line.into_any_element()
}
