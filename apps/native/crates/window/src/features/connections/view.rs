//! The services, drawn by the kit (the renderer's `features/connections/ConnectionsView.tsx`): one kind as one list, as a
//! step of the welcome asks, or all of them, as a dialog over a project has them: the code hosts beside the trackers.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::primitives::{Heading, HeadingLevel, Problem, Skeleton};
use althar_kit_setup::{Connections, ServiceConnection, ServiceOption};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, Role, StatefulInteractiveElement as _, Window, div,
};

use super::model::ConnectionsModel;
use super::ways::{ServiceKind, connections_of, services_of};
use crate::shared::words::{service_brand, service_id, service_name, service_named};
use althar_contract::Service;

use crate::shared::window::read_failed::read_failed;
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

/// Which services are drawn, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawn {
    /// Only one kind, as one list: the code hosts, or the trackers, as a step of the welcome asks.
    Only(ServiceKind),
    /// Code hosts beside trackers, each column saying what that kind is for.
    Columns,
}

/// The services, each with who the person is there, or how to connect it.
pub fn connections(
    id: impl Into<ElementId>,
    model: &Rc<ConnectionsModel>,
    drawn: Drawn,
    on_connect: OnConnect,
) -> El {
    let id = id.into();
    let sub = |name: &'static str| -> ElementId { (id.clone(), name).into() };
    let t = &words().app.connections.connections_view;
    let root = el(&STYLES, "connections").id(id.clone());
    let Some(list) = model.list() else {
        return match model.error() {
            Some(error) => root.element(read_failed("connections-failed", error, model.reads())),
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
    let connected = connections_of(&list);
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
    let titles = &t.columns;
    // What a kind is called, and what it is for.
    let titled = |kind: ServiceKind| match kind {
        ServiceKind::Hosts => (titles.hosts.title, titles.hosts.note),
        ServiceKind::Trackers => (titles.trackers.title, titles.trackers.note),
    };
    let list_of = |kind: ServiceKind| {
        // Under a heading that says what they are for, a row says only where the projects' code is.
        let services = services_of(&list, false)
            .into_iter()
            .filter(|one| kind.has(one.service))
            .map(|one| ServiceOption {
                id: service_id(one.service).into(),
                name: service_name(one.service).into(),
                brand: Some(service_mark(service_brand(one.service))),
                what: one.what.map(Into::into),
                self_hosted: one.self_hosted,
                workspaces: one.workspaces,
            })
            .collect();
        let shown = connected
            .iter()
            .cloned()
            .map(|one| ServiceConnection {
                id: one.id.into(),
                service: service_id(one.service).into(),
                account: one.account.into(),
                instance: one.instance.map(Into::into),
                workspace: one.workspace.map(Into::into),
                needs_sign_in: one.needs_sign_in,
            })
            .collect();
        let (again, by_id, disconnecting) = (on_connect.clone(), connected.clone(), model.clone());
        let id = match kind {
            ServiceKind::Hosts => "hosts",
            ServiceKind::Trackers => "trackers",
        };
        Connections::new(sub(id), titled(kind).0, services, shown)
            .on_connect(open(false))
            .on_add_server(open(true))
            // The same walk as the first: the sign-in picks the workspace, and one already connected is renewed, not
            // doubled.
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
            .on_disconnect(move |id, _, _| disconnecting.disconnect(id))
    };
    let root = match drawn {
        Drawn::Only(kind) => root.element(list_of(kind)),
        Drawn::Columns => root.child(el(&STYLES, "columns").children(
            [ServiceKind::Hosts, ServiceKind::Trackers].map(|kind| {
                let (title, note) = titled(kind);
                el(&STYLES, "column")
                    .tag("section")
                    .on(div()
                        .id(sub(match kind {
                            ServiceKind::Hosts => "hosts-column",
                            ServiceKind::Trackers => "trackers-column",
                        }))
                        .role(Role::Region)
                        .aria_label(title))
                    .observed()
                    .child(el(&STYLES, "columnTitle").styling(Heading::new(
                        sub(match kind {
                            ServiceKind::Hosts => "hosts-title",
                            ServiceKind::Trackers => "trackers-title",
                        }),
                        HeadingLevel::H3,
                        title,
                    )))
                    .child(el(&STYLES, "columnNote").tag("p").text(note))
                    .element(list_of(kind))
            }),
        )),
    };
    match model.error() {
        Some(error) => root.element(Problem::new(sub("problem"), error)),
        None => root,
    }
}
