//! `setup/SkillSheet`: `<SkillSheet skill agents projects onBack onRoles onProject onUpdate onRemove />`.

use althar_kit_setup::tool_tiles::{SkillSheet, SkillTileModel, ToolAgentView, ToolProjectView};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/ToolTiles/SkillSheet.tsx",
        "SkillSheet",
        skill_sheet,
    );
}

fn skill_sheet(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let skill: SkillTileModel = props.get("skill").expect("a SkillSheet is given its skill");
    let agents: Vec<ToolAgentView> = props.get("agents").unwrap_or_default();
    let projects: Vec<ToolProjectView> = props.get("projects").unwrap_or_default();
    let on_back = props.handler("onBack");
    let mut sheet = SkillSheet::new(props.id(), skill, agents, projects, move |_, _| {
        if let Some(on) = &on_back {
            on.call(());
        }
    })
    .updating(props.bool("updating"))
    .removing(props.bool("removing"))
    .remove_error(props.get::<SharedString>("removeError"));
    if let Some(on) = props.handler("onRoles") {
        sheet = sheet.on_roles(move |roles, _, _| {
            on.call((roles.iter().map(|role| role.name()).collect::<Vec<_>>(),))
        });
    }
    if let Some(on) = props.handler("onProject") {
        sheet =
            sheet.on_project(move |project, on_now, _, _| on.call((project.to_string(), on_now)));
    }
    if let Some(on) = props.handler("onUpdate") {
        sheet = sheet.on_update(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRemove") {
        sheet = sheet.on_remove(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
