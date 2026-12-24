//! Settings' Code hosts and trackers (`features/connections/CodeHostsSection.tsx`): what is connected, a module each, with
//! Disconnect at its end; then every other service the workspace can connect, by its mark and name, those where a
//! project's code already is first. Adding another of a connected service is the section's action. Connect, Sign in again
//! and Add open the service's walk in, in place of the page, and it comes back as the walk ends.

use std::rc::Rc;

use althar_contract::ConnectionList;
use althar_kit::css::{Module, el};
use althar_kit::foundations::BrandMark;
use althar_kit::foundations::IconName;
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Menu, MenuItem, Problem, ProblemSize,
};
use althar_kit_setup::control_center::{ControlLine, ControlTone};
use althar_kit_setup::{ConnectCardAlign, SettingDrill, SettingGroup, SettingItem, SettingItems};
use althar_words::words;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement, SharedString, Window};

use crate::features::connections::flow_view::connect_flow;
use crate::features::connections::model::ConnectionsModel;
use crate::features::connections::view::Connecting;
use crate::features::connections::walk::Connect;
use crate::features::connections::ways::{
    ConnectionShown, ServiceKind, ServiceShown, connections_of, host_of, services_of,
};
use crate::shared::window::pending_view::part_pending;
use crate::shared::window::read_failed::read_failed;
use crate::shared::words::{service_brand, service_id, service_name};
use crate::views::brands::service_mark;

static HOSTS: Module = Module::new("renderer/features/connections/Connections.module.css");

/// Opens a walk in, under the name of the module it opened from.
pub type OnWalk = Rc<dyn Fn(Connecting, SharedString, &mut Window, &mut App)>;

/// The walk open in place of the page.
pub fn walking(
    title: SharedString,
    walk: &Rc<Connect>,
    home: &str,
    on_back: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    SettingDrill::new(
        "code-hosts-walk",
        title,
        words().app.connections.code_hosts.back,
        connect_flow(
            "code-hosts-flow",
            walk,
            home,
            false,
            ConnectCardAlign::Start,
        ),
    )
    .on_back(on_back)
    .takes_focus()
    .into_any_element()
}

/// Both kinds, the code hosts and the trackers, each a section; none until the list is read.
pub fn code_hosts(model: &Rc<ConnectionsModel>, on_walk: &OnWalk) -> Vec<AnyElement> {
    let Some(list) = model.list() else {
        let reading = words().app.connections.connections_view.reading;
        return vec![match model.error() {
            Some(error) => {
                read_failed("code-hosts-unread", error, model.reads()).into_any_element()
            }
            None => part_pending("code-hosts-reading", reading).into_any_element(),
        }];
    };
    let mut parts: Vec<AnyElement> = [ServiceKind::Hosts, ServiceKind::Trackers]
        .into_iter()
        .filter_map(|kind| kind_section(kind, &list, model, on_walk))
        .collect();
    parts.extend(model.error().map(|error| {
        Problem::new("code-hosts-failed", error)
            .size(ProblemSize::Small)
            .into_any_element()
    }));
    parts
}

/// Another of a connected service, added beside it: a company's own server, or another of its workspaces.
#[derive(Clone)]
struct Adding {
    service: althar_contract::Service,
    server: bool,
}

fn kind_section(
    kind: ServiceKind,
    list: &ConnectionList,
    model: &Rc<ConnectionsModel>,
    on_walk: &OnWalk,
) -> Option<AnyElement> {
    let t = &words().app.connections.code_hosts;
    // The section's ⓘ says what the kind is for, so a service says only where the projects' code is on it.
    let services: Vec<ServiceShown> = services_of(list, false)
        .into_iter()
        .filter(|one| kind.has(one.service))
        .collect();
    if services.is_empty() {
        return None;
    }
    let (id, title, note, offered_label) = match kind {
        ServiceKind::Hosts => (
            "code-hosts",
            t.kinds.hosts.title,
            t.kinds.hosts.note,
            t.kinds.hosts.offered,
        ),
        ServiceKind::Trackers => (
            "trackers",
            t.kinds.trackers.title,
            t.kinds.trackers.note,
            t.kinds.trackers.offered,
        ),
    };
    let connections = connections_of(list);
    let is_connected = |one: &ServiceShown| connections.iter().any(|it| it.service == one.service);
    let adds: Vec<Adding> = services
        .iter()
        .filter(|one| is_connected(one) && (one.self_hosted || one.workspaces))
        .map(|one| Adding {
            service: one.service,
            server: one.self_hosted,
        })
        .collect();
    let (connected, mut offered): (Vec<_>, Vec<_>) =
        services.iter().cloned().partition(|one| is_connected(one));
    // What isn't connected yet, offered after what is: first where a project's code already is.
    offered.sort_by_key(|one| one.what.is_none());
    let mut group = SettingGroup::new(id, title).note(note);
    if !adds.is_empty() {
        group = group.action(add_action(id, adds, on_walk));
    }
    let any = !connected.is_empty();
    if any {
        let rows = connected.iter().flat_map(|service| {
            connections
                .iter()
                .filter(|one| one.service == service.service)
                .map(|one| connected_item(one, model, on_walk))
        });
        group = group.child(
            SettingItems::new((ElementId::from(id), "connected"))
                .label(title)
                .items(rows),
        );
    }
    if !offered.is_empty() {
        if any {
            group = group.child(el(&HOSTS, "offeredLabel").tag("p").text(t.another));
        }
        let rows = offered.into_iter().map(|one| {
            let (service, name, on_walk) =
                (one.service, service_name(one.service), on_walk.clone());
            let mut item =
                SettingItem::new((ElementId::from("offered"), service_id(service)), name)
                    .mark(BrandMark::new(service_mark(service_brand(service))).size(16.))
                    .control(
                        Button::new((ElementId::from("connect"), service_id(service)), t.connect)
                            .size(ButtonSize::Small)
                            .aria_label(t.connect_one(name))
                            .on_click(move |_, window, cx| {
                                on_walk(walk_in(service, None, false), name.into(), window, cx)
                            }),
                    );
            if let Some(what) = one.what {
                item = item.detail(what);
            }
            item
        });
        group = group.child(
            SettingItems::new((ElementId::from(id), "offered"))
                .label(if any { offered_label } else { title })
                .items(rows),
        );
    }
    Some(group.into_any_element())
}

fn walk_in(service: althar_contract::Service, again: Option<String>, server: bool) -> Connecting {
    Connecting {
        service,
        again,
        server,
    }
}

/// A connection to a service: who Althar is there, or that it is signed out, with Sign in again; Disconnect on hover.
fn connected_item(
    one: &ConnectionShown,
    model: &Rc<ConnectionsModel>,
    on_walk: &OnWalk,
) -> SettingItem {
    let t = &words().app.connections.code_hosts;
    let service = one.service;
    // Where it reaches, where it isn't the hosted service: its workspace, or its server.
    let place = one
        .workspace
        .clone()
        .or_else(|| one.instance.as_deref().map(host_of));
    let name = match &place {
        Some(place) => t.named(service_name(service), place),
        None => service_name(service).to_owned(),
    };
    let which = place.unwrap_or_else(|| service_name(service).to_owned());
    let (disconnecting, id) = (model.clone(), one.id.clone());
    let key = SharedString::from(one.id.clone());
    let mut item = SettingItem::new((ElementId::from("connection"), key.clone()), name.clone())
        .mark(BrandMark::new(service_mark(service_brand(service))).size(16.))
        .actions(
            Button::new((ElementId::from("disconnect"), key.clone()), t.disconnect)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .aria_label(t.disconnect_one(&which))
                .on_click(move |_, _, _| disconnecting.disconnect(&id)),
        );
    if one.needs_sign_in {
        let (on_walk, id) = (on_walk.clone(), one.id.clone());
        item = item
            .detail_saying(
                t.signed_out(&one.account),
                althar_kit_setup::Said::element(
                    ControlLine::new(Some(ControlTone::Yours)).words(t.signed_out(&one.account)),
                ),
            )
            .control(
                Button::new((ElementId::from("sign-in"), key), t.sign_in_again)
                    .variant(ButtonVariant::Signal)
                    .size(ButtonSize::Small)
                    .aria_label(t.sign_in_again_to(&which))
                    .on_click(move |_, window, cx| {
                        on_walk(
                            walk_in(service, Some(id.clone()), false),
                            name.clone().into(),
                            window,
                            cx,
                        )
                    }),
            );
    } else {
        item = item.detail(t.connected(&one.account));
    }
    item
}

/// The section's Add: another of the one service that takes one, or a menu of those that do.
fn add_action(id: &'static str, adds: Vec<Adding>, on_walk: &OnWalk) -> AnyElement {
    let t = &words().app.connections.code_hosts;
    let button = |words: &'static str| {
        Button::new((ElementId::from(id), "add"), words)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .icon(IconName::Plus)
    };
    let one_of = |server: bool| {
        if server {
            t.add.server
        } else {
            t.add.workspace
        }
    };
    if let [only] = adds.as_slice() {
        let (only, on_walk) = (only.clone(), on_walk.clone());
        return button(one_of(only.server))
            .on_click(move |_, window, cx| {
                on_walk(
                    walk_in(only.service, None, only.server),
                    service_name(only.service).into(),
                    window,
                    cx,
                )
            })
            .into_any_element();
    }
    let (servers, workspaces) = (
        adds.iter().any(|one| one.server),
        adds.iter().any(|one| !one.server),
    );
    let (label, words) = match (servers, workspaces) {
        (true, false) => (t.add_label.server, t.add.server),
        (false, true) => (t.add_label.workspace, t.add.workspace),
        _ => (t.add_label.either, t.add.either),
    };
    let mut menu = Menu::new((ElementId::from(id), "adds"), button(words), label);
    for one in adds {
        let name = service_name(one.service);
        let on_walk = on_walk.clone();
        let words = if one.server {
            t.add_one.server(name)
        } else {
            t.add_one.workspace(name)
        };
        menu = menu.child(MenuItem::new(words).on_select(move |_, window, cx| {
            on_walk(
                walk_in(one.service, None, one.server),
                name.into(),
                window,
                cx,
            )
        }));
    }
    menu.into_any_element()
}
