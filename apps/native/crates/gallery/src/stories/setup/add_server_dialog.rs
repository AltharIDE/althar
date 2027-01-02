//! `setup/AddServerDialog`: `<AddServerDialog start? sync agents taken? busy? error? onAdd onClose />`.

use althar_kit::css::El;
use althar_kit_setup::tool_tiles::{AddServerDialog, ServerStarter, ToolAgentView};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/ToolTiles/AddServerDialog.tsx",
        "AddServerDialog",
        add_server_dialog,
    );
}

fn add_server_dialog(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let agents: Vec<ToolAgentView> = props.get("agents").unwrap_or_default();
    let on_close = props.handler("onClose");
    let mut dialog = AddServerDialog::new(props.id(), props.bool("sync"), agents, move |_, _| {
        if let Some(on) = &on_close {
            on.call(());
        }
    })
    .start(props.get::<ServerStarter>("start"))
    .taken(props.get::<Vec<SharedString>>("taken").unwrap_or_default())
    .busy(props.bool("busy"))
    .error(props.get::<SharedString>("error"));
    if let Some(on) = props.handler("onAdd") {
        dialog = dialog.on_add(move |server, agents, _, _| {
            on.call((
                serde_json::json!({
                    "name": server.name,
                    "url": server.url,
                    "command": server.command,
                    "args": server.args,
                    "env": server.env,
                    "headers": server.headers,
                }),
                agents
                    .iter()
                    .map(|agent| agent.to_string())
                    .collect::<Vec<_>>(),
            ))
        });
    }
    // The story's component is `display: contents`: its root takes no room of its own.
    El::new()
        .style("display", "contents")
        .style("width", "0")
        .element(dialog)
        .into_any_element()
}
