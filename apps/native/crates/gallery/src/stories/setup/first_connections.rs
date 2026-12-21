//! `setup/FirstConnections`: a new project's card for its code host and tracker, and its walk in.

use althar_kit_setup::{
    FirstConnections, FirstConnectionsCantPush, FirstConnectionsHost, FirstConnectionsRow,
    FirstConnectionsService,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};
use std::rc::Rc;

use super::connect_parts::rich;
use crate::tree::{Props, Registry};

const CARD: &str = "src/setup/FirstConnections/FirstConnections.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(CARD, "FirstConnections", first_connections);
}

fn first_connections(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut card = FirstConnections::new(props.id());
    if let Some(host) = props.get::<FirstConnectionsHost>("host") {
        card = card.host(host);
    }
    card = card
        .hosts(
            props
                .get::<Vec<FirstConnectionsService>>("hosts")
                .unwrap_or_default(),
        )
        .trackers(
            props
                .get::<Vec<FirstConnectionsService>>("trackers")
                .unwrap_or_default(),
        );
    let cant_push = props
        .list("cantPush")
        .into_iter()
        .filter_map(|one| {
            let heard = one.handler("onConnectAgain");
            Some(FirstConnectionsCantPush {
                id: one.text("id"),
                service: one.get("service")?,
                names: one.get::<Vec<SharedString>>("names").unwrap_or_default(),
                why: one.text("why"),
                on_connect_again: heard
                    .map(|heard| Rc::new(move |_: &mut Window, _: &mut App| heard.call(())) as _),
            })
        })
        .collect();
    card = card.cant_push(cant_push);
    let rows = props
        .list("rows")
        .into_iter()
        .map(|row| FirstConnectionsRow {
            id: row.text("id"),
            mark: row
                .node("mark")
                .unwrap_or_else(|| gpui_kit::div().into_any_element()),
            name: row.text("name"),
            note: rich(&row, "note"),
            end: row.node("end"),
        })
        .collect();
    card = card.rows(rows);
    if let Some(heard) = props.handler("onConnect") {
        card = card.on_connect(move |service, _, _| heard.call(service.to_string()));
    }
    if let Some(heard) = props.handler("onHide") {
        card = card.on_hide(move |_, _| heard.call(()));
    }
    if let Some(walk) = props.node("walk") {
        card = card.walk(walk);
    }
    card.into_any_element()
}
