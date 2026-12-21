//! `setup/AgentsAway`: `<AgentsAway agents onInstall? onHelp? />`.

use althar_kit_setup::{AgentsAway, RuntimeEntry};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/setup/AgentsAway/AgentsAway.tsx",
        "AgentsAway",
        agents_away,
    );
}

fn agents_away(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let agents = props
        .list("agents")
        .into_iter()
        .map(|row| row.de::<RuntimeEntry>())
        .collect();
    let mut away = AgentsAway::new(props.id(), agents);
    if let Some(on) = props.handler("onInstall") {
        away = away.on_install(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onHelp") {
        away = away.on_help(move |id, _, _| on.call(id.to_string()));
    }
    away.into_any_element()
}
