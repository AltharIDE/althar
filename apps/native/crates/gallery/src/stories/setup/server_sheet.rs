//! `setup/ServerSheet`: `<ServerSheet server agents projects sync files tools? onBack onRoles … />`.

use althar_kit_setup::tool_tiles::{
    ServerSheet, ServerTileModel, ToolAgentView, ToolFileView, ToolProjectView,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/ToolTiles/ServerSheet.tsx",
        "ServerSheet",
        server_sheet,
    );
}

fn server_sheet(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let server: ServerTileModel = props
        .get("server")
        .expect("a ServerSheet is given its server");
    let agents: Vec<ToolAgentView> = props.get("agents").unwrap_or_default();
    let projects: Vec<ToolProjectView> = props.get("projects").unwrap_or_default();
    let files: Option<Vec<ToolFileView>> = props.get("files");
    let mut sheet = ServerSheet::new(
        props.id(),
        server,
        agents,
        projects,
        props.bool("sync"),
        files,
    )
    .files_error(props.get::<SharedString>("filesError"))
    .tools(props.get::<u32>("tools"))
    .removing(props.bool("removing"))
    .remove_error(props.get::<SharedString>("removeError"));
    if let Some(on) = props.handler("onBack") {
        sheet = sheet.on_back(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRetryFiles") {
        sheet = sheet.on_retry_files(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRoles") {
        sheet = sheet.on_roles(move |roles, _, _| {
            on.call((roles.iter().map(|role| role.name()).collect::<Vec<_>>(),))
        });
    }
    if let Some(on) = props.handler("onProject") {
        sheet =
            sheet.on_project(move |project, on_now, _, _| on.call((project.to_string(), on_now)));
    }
    if let Some(on) = props.handler("onKeepOut") {
        sheet = sheet.on_keep_out(move |agent, out, _, _| on.call((agent.to_string(), out)));
    }
    if let Some(on) = props.handler("onUseWay") {
        sheet = sheet.on_use_way(move |agent, _, _| on.call((agent.to_string(),)));
    }
    if let Some(on) = props.handler("onSignIn") {
        sheet = sheet.on_sign_in(move |agent, _, _| on.call((agent.to_string(),)));
    }
    if let Some(on) = props.handler("onRemove") {
        sheet = sheet.on_remove(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
