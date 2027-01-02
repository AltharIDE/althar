//! `setup/Connections`: the code hosts and trackers Althar reaches for you: each service, who you are signed in as
//! there, or the one press that connects it.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark, Icon, IconName},
    primitives::{ActionButton, ActionTone, Button, Flush},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/Connections/Connections.module.css");

/// A service Althar can reach.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceOption {
    /// The service: github, jira.
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    /// A line on it while it isn't connected: what it is for, or where the projects' code on it is.
    #[serde(default)]
    pub what: Option<SharedString>,
    /// A company's own server can be connected too.
    #[serde(default)]
    pub self_hosted: bool,
    /// A sign-in reaches one of its workspaces, and another can be connected beside it: Linear's.
    #[serde(default)]
    pub workspaces: bool,
}

/// One connection to a service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceConnection {
    pub id: SharedString,
    /// Which service, by its id.
    pub service: SharedString,
    /// Who it signs in as: a login, or a name.
    pub account: SharedString,
    /// Its server, when it isn't the hosted service.
    #[serde(default)]
    pub instance: Option<SharedString>,
    /// The workspace it reaches, by its name, where a sign-in reaches one.
    #[serde(default)]
    pub workspace: Option<SharedString>,
    /// Its token stopped working: it needs signing in again.
    #[serde(default)]
    pub needs_sign_in: bool,
}

type ById = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The services Althar can reach for you, each with who you are there, or how to connect it. A service's connections
/// sit in one soft group under its name, a row each: where it reaches, who it signs in as, and its own Disconnect.
#[derive(IntoElement)]
pub struct Connections {
    id: ElementId,
    /// What the list is, for a screen reader: Code hosts and trackers.
    label: SharedString,
    services: Vec<ServiceOption>,
    connections: Vec<ServiceConnection>,
    on_connect: Option<ById>,
    on_sign_in_again: Option<ById>,
    on_add_server: Option<ById>,
    on_add_workspace: Option<ById>,
    on_disconnect: Option<ById>,
    style: StyleRefinement,
}

impl Connections {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        services: Vec<ServiceOption>,
        connections: Vec<ServiceConnection>,
    ) -> Connections {
        Connections {
            id: id.into(),
            label: label.into(),
            services,
            connections,
            on_connect: None,
            on_sign_in_again: None,
            on_add_server: None,
            on_add_workspace: None,
            on_disconnect: None,
            style: StyleRefinement::default(),
        }
    }

    /// Opens a service's walk in.
    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Connections {
        self.on_connect = Some(Rc::new(on));
        self
    }

    /// Opens a connection's walk in again, for a new token or sign-in.
    pub fn on_sign_in_again(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Connections {
        self.on_sign_in_again = Some(Rc::new(on));
        self
    }

    /// Opens a service's walk in at a company's own server. Without it, a connected service offers none.
    pub fn on_add_server(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Connections {
        self.on_add_server = Some(Rc::new(on));
        self
    }

    /// Opens a service's walk in for another of its workspaces. Without it, a connected service offers none.
    pub fn on_add_workspace(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Connections {
        self.on_add_workspace = Some(Rc::new(on));
        self
    }

    pub fn on_disconnect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Connections {
        self.on_disconnect = Some(Rc::new(on));
        self
    }
}

impl Styled for Connections {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// `new URL(url).host`, or the text itself where it isn't one.
fn host_of(url: &str) -> SharedString {
    match url.split_once("://") {
        Some((scheme, rest)) if !scheme.is_empty() => {
            let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
            let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
            host.to_lowercase().into()
        }
        _ => url.to_owned().into(),
    }
}

fn by_id(
    on: &Option<ById>,
    id: &SharedString,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let (on, id) = (on.clone(), id.clone());
    move |_, window, cx| {
        if let Some(on) = &on {
            on(&id, window, cx)
        }
    }
}

fn actions() -> El {
    el(&STYLES, "actions").tag("span")
}

impl RenderOnce for Connections {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.connections;
        let id = self.id.clone();
        let mut list = el(&STYLES, "list")
            .tag("ul")
            .id(id.clone())
            .on(div()
                .id((id.clone(), "list"))
                .role(Role::List)
                .aria_label(self.label.clone()))
            .observed()
            .refine(&self.style);
        for service in &self.services {
            let sid: ElementId = (id.clone(), service.id.clone()).into();
            let mine: Vec<&ServiceConnection> = self
                .connections
                .iter()
                .filter(|connection| connection.service == service.id)
                .collect();
            let mark = match service.brand {
                Some(brand) => BrandMark::new(brand).size(18.).into_any_element(),
                None => Icon::new(IconName::Plug).size(16.).into_any_element(),
            };
            // `.head`'s `grid-template-areas` (mark name actions / mark status actions) isn't read by the engine: the
            // areas are said as grid lines, as a stand-in, where there is a status line (wide only; the narrow form
            // `. status status` needs the engine's areas and a container query on an inline style).
            let placed = mine.is_empty();
            let mut head = el(&STYLES, "row")
                .class(&STYLES, "head")
                .child(
                    el(&STYLES, "mark")
                        .tag("span")
                        .when(placed, |mark| {
                            mark.style("grid-column", "1").style("grid-row", "1 / 3")
                        })
                        .element(mark),
                )
                .child(
                    el(&STYLES, "name")
                        .tag("span")
                        .when(placed, |name| {
                            name.style("grid-column", "2").style("grid-row", "1")
                        })
                        .text(service.name.clone()),
                );
            if mine.is_empty() {
                let said = match &service.what {
                    Some(what) if !what.is_empty() => format!("{} · {what}", t.not_connected),
                    _ => t.not_connected.to_string(),
                };
                head = head
                    .child(
                        el(&STYLES, "line")
                            .class(&STYLES, "status")
                            .tag("span")
                            .style("grid-column", "2")
                            .style("grid-row", "2")
                            .text(said),
                    )
                    .child(
                        actions()
                            .style("grid-column", "3")
                            .style("grid-row", "1 / 3")
                            .element(
                                Button::new((sid.clone(), "connect"), t.connect)
                                    .on_click(by_id(&self.on_connect, &service.id)),
                            ),
                    );
            } else if service.self_hosted && self.on_add_server.is_some() {
                head = head.child(
                    actions().element(
                        ActionButton::new((sid.clone(), "add-server"), t.add_server)
                            .icon(IconName::Plus)
                            .flush(Flush::End)
                            .on_click(by_id(&self.on_add_server, &service.id)),
                    ),
                );
            } else if !service.self_hosted && service.workspaces && self.on_add_workspace.is_some()
            {
                head = head.child(
                    actions().element(
                        ActionButton::new(
                            (sid.clone(), "add-workspace"),
                            t.add_workspace(&service.name),
                        )
                        .icon(IconName::Plus)
                        .flush(Flush::End)
                        .on_click(by_id(&self.on_add_workspace, &service.id)),
                    ),
                );
            }
            let mut item = el(&STYLES, "service")
                .tag("li")
                .on(div().id(sid.clone()).role(Role::ListItem))
                .observed()
                .child(head);
            if !mine.is_empty() {
                let mut rows = el(&STYLES, "rows")
                    .tag("ul")
                    .on(div()
                        .id((sid.clone(), "rows"))
                        .role(Role::List)
                        .aria_label(service.name.clone()))
                    .observed();
                for connection in mine {
                    let cid: ElementId = (sid.clone(), connection.id.clone()).into();
                    let where_ = connection
                        .workspace
                        .clone()
                        .or_else(|| connection.instance.as_ref().map(|url| host_of(url)));
                    let (first, then, which): (SharedString, Option<SharedString>, SharedString) =
                        match where_ {
                            None => (
                                t.signed_in_as(&connection.account).into(),
                                None,
                                service.name.clone(),
                            ),
                            Some(where_) => {
                                (where_.clone(), Some(connection.account.clone()), where_)
                            }
                        };
                    let mut who = el(&STYLES, "who").tag("span").child(
                        el(&STYLES, "first")
                            .tag("span")
                            .attr("title", first.clone())
                            .text(first),
                    );
                    if let Some(then) = then {
                        who = who.child(
                            el(&STYLES, "then")
                                .tag("span")
                                .attr("title", then.clone())
                                .text(then),
                        );
                    }
                    let mut buttons = actions().element({
                        let button = ActionButton::new((cid.clone(), "disconnect"), t.disconnect)
                            .aria_label(t.disconnect_one(&which))
                            .on_click(by_id(&self.on_disconnect, &connection.id));
                        if connection.needs_sign_in {
                            button
                        } else {
                            button.flush(Flush::End)
                        }
                    });
                    if connection.needs_sign_in {
                        buttons = buttons.element(
                            ActionButton::new((cid.clone(), "sign-in-again"), t.sign_in_again)
                                .aria_label(t.sign_in_again_to(&which))
                                .tone(ActionTone::Strong)
                                .flush(Flush::End)
                                .on_click(by_id(&self.on_sign_in_again, &connection.id)),
                        );
                    }
                    let mut li = el(&STYLES, "connection")
                        .tag("li")
                        .on(div().id(cid).role(Role::ListItem))
                        .observed();
                    if connection.needs_sign_in {
                        li = li.class(&STYLES, "needs");
                    }
                    rows = rows.child(li.child(who).child(buttons));
                }
                item = item.child(rows);
            }
            list = list.child(item);
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};
    use serde_json::json;

    use super::{Connections, ServiceOption};
    use crate::harness::{app, frame, nodes, open};

    #[test]
    fn draws_a_plug_for_a_service_with_no_mark_of_its_own() {
        let services: Vec<ServiceOption> =
            serde_json::from_value(json!([{ "id": "forgejo", "name": "Forgejo" }]))
                .expect("the service reads");
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            Connections::new(
                "connections",
                "Code hosts and trackers",
                services.clone(),
                vec![],
            )
            .into_any_element()
        });
        // One row for the service, with its name and its one Connect; its mark is the kit's plug, as the web's test
        // compares (`Icon plug 16`: the native kit draws it with the same `Icon`, which a node doesn't expose).
        let all = nodes(cx);
        assert_eq!(
            all.iter()
                .filter(|n| n.node.role() == Role::ListItem)
                .count(),
            1
        );
        assert!(
            all.iter()
                .any(|n| n.node.role() == Role::Button && n.node.label() == Some("Connect"))
        );
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted: Vec<String> = cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        });
        assert!(painted.iter().any(|line| line == "Forgejo"));
    }
}
