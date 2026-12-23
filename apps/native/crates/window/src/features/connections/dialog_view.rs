//! Connecting over a project's view, its settings, its repositories or a new project: a dialog (the renderer's
//! `features/connections/ConnectDialog.tsx`). Opened on one service, it is that service's walk in, at a sign-in card's
//! width, a step at a time, and it closes as the walk ends. Opened on all of them, it is the code hosts and trackers, and
//! Connect on one walks in to it in their place, coming back to them as the walk ends. The walk's way back, before the
//! title, steps it back; at its start it goes back to the list. While a walk is open, a press outside leaves it open.
//!
//! The web's list is in two columns, each saying what it is for; here the services are the one list Settings draws.

use std::rc::{Rc, Weak};

use althar_client::Workspace;
use althar_contract::{ConnectionList, ConnectionSummaryState, Product};
use althar_kit::primitives::{Button, Dialog};
use althar_kit_setup::ConnectCardAlign;
use althar_words::words;
use gpui_kit::{AnyElement, ElementId, IntoElement as _, ParentElement as _};

use super::flow_view::connect_flow;
use super::model::ConnectionsModel;
use super::view::{Connecting, Drawn, connections};
use super::walk::{Connect, Opens};
use super::ways::{products_of, service_name};
use crate::host::Hosted;
use crate::model::{Scope, State};
use crate::shared::repositories::host_repositories::service_of_product;
use crate::shared::repositories::projects_here::connections_of;
use crate::shared::repositories::remotes::hostname_of;

/// What Connect opens on: the walk in to one service, or all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    All,
    One(Connecting),
}

/// What Connect opens on for a product on a server, by its host name (the hosted service's where it is none): its
/// connection's sign-in again, where that is all it needs; the service's walk in, where it isn't connected; and all of
/// them, where it is, to see it or let it go.
pub fn opening_for(list: Option<&ConnectionList>, product: Product, at: Option<&str>) -> Opening {
    let hosted = list.and_then(|list| {
        products_of(list)
            .find(|option| option.product == product)
            .and_then(|option| option.hosted_url.as_deref().map(hostname_of))
    });
    let host = at.map(str::to_owned).or(hosted);
    let there: Vec<_> = connections_of(list)
        .filter(|one| {
            one.product == product
                && host
                    .as_ref()
                    .is_none_or(|host| hostname_of(&one.web_url) == *host)
        })
        .collect();
    if there
        .iter()
        .any(|one| one.state == ConnectionSummaryState::Ready)
    {
        return Opening::All;
    }
    Opening::One(Connecting {
        service: service_of_product(product),
        again: there.first().map(|out| out.id.clone()),
        server: false,
    })
}

struct Open {
    /// Opened on all of them: a walk ends back at the list.
    listed: bool,
    walk: Option<Rc<Connect>>,
}

/// How far down the window it stands, and the most of it that it takes (`Connections.module.css`'s `.dialog`).
const STANDS: (f32, f32) = (0.1, 0.8);

/// The dialog, kept by the screen it opens over.
pub struct ConnectDialog {
    workspace: Rc<Workspace>,
    host: Hosted,
    connections: Rc<ConnectionsModel>,
    scope: Scope,
    open: State<Option<Open>>,
    me: Weak<ConnectDialog>,
}

impl ConnectDialog {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Hosted,
        connections: Rc<ConnectionsModel>,
        scope: &Scope,
    ) -> Rc<ConnectDialog> {
        Rc::new_cyclic(|me| ConnectDialog {
            workspace,
            host,
            connections,
            scope: scope.clone(),
            open: State::new(None, scope),
            me: me.clone(),
        })
    }

    pub fn open(&self, opening: Opening) {
        self.close();
        self.open.set(Some(Open {
            listed: opening == Opening::All,
            walk: None,
        }));
        if let Opening::One(connecting) = opening {
            self.walk(connecting);
        }
    }

    /// Walks in to a service, in the list's place.
    fn walk(&self, connecting: Connecting) {
        let me = self.me.clone();
        let walk = Connect::new(
            self.workspace.clone(),
            self.host.clone(),
            Opens {
                service: connecting.service,
                again: connecting.again,
                server: connecting.server,
            },
            &self.scope,
            move || {
                if let Some(me) = me.upgrade() {
                    me.ended();
                }
            },
        );
        self.open.update(|open| {
            if let Some(open) = open {
                open.walk = Some(walk);
            }
        });
    }

    /// The walk ended: back to the list it was opened from, else closed.
    fn ended(&self) {
        // Taken out before it closes, as closing it says it changed.
        let walk = self.open.update(|open| match open {
            Some(Open { listed: true, walk }) => walk.take(),
            _ => open.take().and_then(|open| open.walk),
        });
        if let Some(walk) = walk {
            walk.close();
        }
    }

    pub fn close(&self) {
        let open = self.open.update(Option::take);
        if let Some(walk) = open.and_then(|open| open.walk) {
            walk.close();
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.read(Option::is_some)
    }

    /// The window came back to the front: a walk in looks at what was brought.
    pub fn came_forward(&self) {
        let walk = self
            .open
            .read(|open| open.as_ref().and_then(|open| open.walk.clone()));
        if let Some(walk) = walk {
            walk.came_forward();
        }
    }

    /// The dialog, where it is open; `home` is the computer what connects is kept on.
    pub fn draw(&self, id: impl Into<ElementId>, home: &str) -> Option<AnyElement> {
        let id = id.into();
        let sub = |name: &'static str| -> ElementId { (id.clone(), name).into() };
        let (listed, walk) = self
            .open
            .read(|open| open.as_ref().map(|open| (open.listed, open.walk.clone())))?;
        let t = &words().app.connections;
        let closing = self.me.clone();
        let close = move || {
            if let Some(me) = closing.upgrade() {
                me.close();
            }
        };
        let Some(walk) = walk else {
            let (done, walking) = (close.clone(), self.me.clone());
            return Some(
                Dialog::new(sub("dialog"), t.connections_view.label, move |_, _| close())
                    .width(720.)
                    .stands(STANDS.0, STANDS.1)
                    .actions([Button::new(sub("done"), t.connect_dialog.done)
                        .on_click(move |_, _, _| done())
                        .into_any_element()])
                    .child(connections(
                        sub("list"),
                        &self.connections,
                        Drawn::Columns,
                        Rc::new(move |connecting, _, _| {
                            if let Some(me) = walking.upgrade() {
                                me.walk(connecting);
                            }
                        }),
                    ))
                    .into_any_element(),
            );
        };
        // A step in, the way back steps the walk back; at its ways, it goes back to all of them, where it came from there.
        let stepped = walk.shown().way.is_some();
        let mut dialog = Dialog::new(sub("dialog"), service_name(walk.service), move |_, _| {
            close();
        })
        .width(480.)
        .stands(STANDS.0, STANDS.1)
        .holding(true);
        if stepped || listed {
            let (stepping, me) = (walk.clone(), self.me.clone());
            dialog = dialog.on_back(move |_, _| {
                if !stepping.back()
                    && let Some(me) = me.upgrade()
                {
                    me.ended();
                }
            });
        }
        if !stepped {
            dialog = dialog.back_label(t.connect_dialog.back_to_list);
        }
        Some(
            dialog
                .child(connect_flow(
                    sub("walk"),
                    &walk,
                    home,
                    false,
                    ConnectCardAlign::Centre,
                ))
                .into_any_element(),
        )
    }
}

impl Drop for ConnectDialog {
    /// Its screen goes: what the walk left under way stops.
    fn drop(&mut self) {
        self.close();
    }
}
