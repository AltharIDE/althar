//! The services, drawn by the kit (the renderer's `features/connections/ConnectionsView.tsx`): one kind as one list, as a
//! step of the welcome asks, or all of them. Its columns are Settings' and come with it.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::primitives::{Problem, Skeleton};
use althar_kit_setup::{Connections, ServiceConnection, ServiceOption};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, Role, StatefulInteractiveElement as _, Window, div,
};

use super::model::ConnectionsModel;
use super::ways::{
    ServiceKind, connections_of, service_brand, service_id, service_name, service_named,
    services_of,
};
use althar_contract::Service;

use crate::views::brands::service_mark;

static STYLES: Module = Module::new("renderer/features/connections/Connections.module.css");

/// A walk in to open: a service, a connection to sign in again, or a company's own server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connecting {
    pub service: Service,
    pub again: Option<String>,
    pub server: bool,
}

pub type OnConnect = Rc<dyn Fn(Connecting, &mut Window, &mut App)>;

/// The services, each with who the person is there, or how to connect it.
pub fn connections(
    id: impl Into<ElementId>,
    model: &Rc<ConnectionsModel>,
    only: Option<ServiceKind>,
    on_connect: OnConnect,
) -> El {
    let id = id.into();
    let sub = |name: &'static str| -> ElementId { (id.clone(), name).into() };
    let t = &words().app.connections.connections_view;
    let root = el(&STYLES, "connections").id(id.clone());
    let Some(list) = model.list() else {
        return match model.error() {
            Some(error) => root.element(Problem::new(sub("failed"), error)),
            // The shape of what is coming, as a part of a screen waits.
            None => root.child(
                El::new()
                    .style("display", "grid")
                    .style("gap", "10px")
                    .on(div()
                        .id(sub("reading"))
                        .role(Role::Status)
                        .aria_label(t.reading))
                    .observed()
                    .element(Skeleton::new(sub("reading-1")).height(36.))
                    .element(Skeleton::new(sub("reading-2")).height(36.))
                    .element(Skeleton::new(sub("reading-3")).height(36.)),
            ),
        };
    };
    // Under a heading that says what they are for, a row says only where the projects' code is.
    let services = services_of(&list, only.is_none())
        .into_iter()
        .filter(|one| only.is_none_or(|only| only.has(one.service)))
        .map(|one| ServiceOption {
            id: service_id(one.service).into(),
            name: service_name(one.service).into(),
            brand: Some(service_mark(service_brand(one.service))),
            what: one.what.map(Into::into),
            self_hosted: one.self_hosted,
            workspaces: one.workspaces,
        })
        .collect();
    let connected = connections_of(&list);
    let label = match only {
        None => t.label,
        Some(ServiceKind::Hosts) => t.columns.hosts.title,
        Some(ServiceKind::Trackers) => t.columns.trackers.title,
    };
    let open = |server: bool| {
        let on_connect = on_connect.clone();
        move |id: &gpui_kit::SharedString, window: &mut Window, cx: &mut App| {
            if let Some(service) = service_named(id) {
                on_connect(
                    Connecting {
                        service,
                        again: None,
                        server,
                    },
                    window,
                    cx,
                );
            }
        }
    };
    let (again, by_id, disconnecting) = (on_connect.clone(), connected.clone(), model.clone());
    let rows = Connections::new(
        sub("list"),
        label,
        services,
        connected
            .into_iter()
            .map(|one| ServiceConnection {
                id: one.id.into(),
                service: service_id(one.service).into(),
                account: one.account.into(),
                instance: one.instance.map(Into::into),
                workspace: one.workspace.map(Into::into),
                needs_sign_in: one.needs_sign_in,
            })
            .collect(),
    )
    .on_connect(open(false))
    .on_add_server(open(true))
    // The same walk as the first: the sign-in picks the workspace, and one already connected is renewed, not doubled.
    .on_add_workspace(open(false))
    .on_sign_in_again(move |id, window, cx| {
        if let Some(one) = by_id.iter().find(|one| one.id == id.as_ref()) {
            again(
                Connecting {
                    service: one.service,
                    again: Some(one.id.clone()),
                    server: false,
                },
                window,
                cx,
            );
        }
    })
    .on_disconnect(move |id, _, _| disconnecting.disconnect(id));
    let root = root.element(rows);
    match model.error() {
        Some(error) => root.element(Problem::new(sub("problem"), error)),
        None => root,
    }
}
