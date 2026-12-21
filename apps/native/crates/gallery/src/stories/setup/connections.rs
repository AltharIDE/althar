//! `setup/Connections`: `<Connections label services connections onConnect onSignInAgain onAddServer? onAddWorkspace?
//! onDisconnect />`.

use althar_kit_setup::{Connections, ServiceConnection, ServiceOption};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/Connections/Connections.tsx",
        "Connections",
        connections,
    );
}

fn connections(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut connections = Connections::new(
        props.id(),
        props.text("label"),
        props
            .get::<Vec<ServiceOption>>("services")
            .unwrap_or_default(),
        props
            .get::<Vec<ServiceConnection>>("connections")
            .unwrap_or_default(),
    );
    if let Some(on) = props.handler("onConnect") {
        connections = connections.on_connect(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onSignInAgain") {
        connections = connections.on_sign_in_again(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onAddServer") {
        connections = connections.on_add_server(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onAddWorkspace") {
        connections = connections.on_add_workspace(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onDisconnect") {
        connections = connections.on_disconnect(move |id, _, _| on.call(id.to_string()));
    }
    connections.into_any_element()
}
