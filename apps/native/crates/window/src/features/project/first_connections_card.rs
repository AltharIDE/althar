//! The first-connections card drawn, and what it holds: the connections it offers from, what each connected host's check
//! says of pushing to the project's repositories, and the walk open in it (the renderer's `FirstConnectionsView`, whose
//! facts are `first_connections_view`'s).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use althar_client::Workspace;
use althar_client::reads::{Again, ReadKey, Watch, keys};
use althar_contract::{Call as _, ConnectionCheck, Lane, calls};
use althar_kit::css::{Module, el};
use althar_kit::primitives::LinkButton;
use althar_kit_setup::{
    ConnectCardAlign, FirstConnections as KitCard, FirstConnectionsCantPush, FirstConnectionsHost,
    FirstConnectionsService as KitService,
};
use gpui_kit::{AnyElement, IntoElement as _};

use super::first_connections_view::{
    CantPush, FirstConnectionsService, May, cant_push_of, code_connections_of,
    first_connections_of, option, text,
};
use super::hidden_cards::HiddenCards;
use crate::features::connections::flow_view::connect_flow;
use crate::features::connections::model::ConnectionsModel;
use crate::features::connections::walk::{Connect, Opens};
use crate::features::connections::ways::{hosts_code, service_id, service_name, service_named};
use crate::host::Hosted;
use crate::model::{Scope, State};
use crate::shared::words::workspace_name;
use crate::state::Saved;
use crate::styles;
use crate::views::brands::service_mark;
use althar_client::workspaces::HERE;

static PROJECT: Module = styles::module("renderer/features/project/Project.module.css");
static STYLES: Module = styles::module("renderer/features/connections/Connections.module.css");

/// A new project's card for its code host and a tracker, while either isn't connected and it wasn't put away.
pub struct FirstCard {
    workspace: Rc<Workspace>,
    host: Hosted,
    saved: Saved,
    project_id: String,
    connections: Rc<ConnectionsModel>,
    hidden: HiddenCards,
    /// What each connected host's sign-in can do, asked for the repositories the project has there now.
    checks: RefCell<Vec<Watch<ConnectionCheck>>>,
    walking: State<Option<Rc<Connect>>>,
    scope: Scope,
    me: Weak<FirstCard>,
}

fn kit(service: FirstConnectionsService) -> KitService {
    KitService {
        id: service_id(service.id).into(),
        name: service.name.into(),
        brand: Some(service_mark(service.brand)),
    }
}

impl FirstCard {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Hosted,
        saved: Saved,
        project_id: &str,
        scope: &Scope,
    ) -> Rc<FirstCard> {
        Rc::new_cyclic(|me| FirstCard {
            connections: ConnectionsModel::new(workspace.clone(), scope, false),
            workspace,
            host,
            saved,
            project_id: project_id.to_owned(),
            hidden: HiddenCards::new(),
            checks: RefCell::default(),
            walking: State::new(None, scope),
            scope: scope.clone(),
            me: me.clone(),
        })
    }

    pub fn set_shown(&self, shown: bool) {
        self.connections.set_shown(shown);
        for check in self.checks.borrow().iter() {
            check.set_shown(shown);
        }
    }

    /// The window came back to the front: a walk in looks at what was brought.
    pub fn came_forward(&self) {
        if let Some(walk) = self.walking.cloned() {
            walk.came_forward();
        }
    }

    /// Walks in to a service, in the rows' place; `again` is a connection to sign in to again.
    fn walk(&self, service: althar_contract::Service, again: Option<String>) {
        self.end();
        let me = self.me.clone();
        let walk = Connect::new(
            self.workspace.clone(),
            self.host.clone(),
            Opens {
                service,
                again,
                server: false,
            },
            &self.scope,
            move || {
                if let Some(me) = me.upgrade() {
                    me.end();
                }
            },
        );
        self.walking.set(Some(walk));
    }

    /// The walk ended: back to the rows, each host asked again.
    fn end(&self) {
        // Taken out before it closes, as closing it says it changed.
        let Some(walk) = self.walking.update(Option::take) else {
            return;
        };
        walk.close();
        let reads = self.workspace.reads();
        for key in reads.keys("connection-check", None) {
            reads.invalidate(&key, Again::Shown, Lane::Immediate);
        }
    }

    /// The checks of the connections that reach the project's code: one no longer asked is let go.
    fn check(&self, reads: Vec<althar_client::reads::Read<ConnectionCheck>>) {
        let mut checks = self.checks.borrow_mut();
        let wanted: Vec<&ReadKey> = reads.iter().map(|read| &read.key).collect();
        if checks.iter().map(Watch::key).eq(wanted) {
            return;
        }
        *checks = reads
            .iter()
            .map(|read| {
                let told = self.scope.clone();
                (self.workspace.reads()).watch(read, true, move || told.changed())
            })
            .collect();
    }

    /// The card, for the project by its name as the connections' places name it; none with nothing to say.
    pub fn draw(&self, project: &str) -> Option<AnyElement> {
        let list = self.connections.list()?;
        let hidden = self.hidden.read_hidden(&self.saved);
        if hidden.contains(&self.project_id) {
            return None;
        }
        // A home's window connects its trackers as it does its code hosts, where the home lets it.
        let calls = self.workspace.calls();
        let may = calls.can_call(calls::ConnectToken::RULES.tag);
        let codes = match may {
            true => code_connections_of(&list, project),
            false => Vec::new(),
        };
        self.check(match calls.can_call(calls::CheckConnection::RULES.tag) {
            true => codes
                .iter()
                .map(|code| {
                    let there = &code.place.repositories;
                    keys::connection_check(&code.connection.id, project, there)
                })
                .collect(),
            false => Vec::new(),
        });
        let offer = first_connections_of(
            &list,
            project,
            May {
                hosts: may,
                trackers: may,
            },
        );
        let checks = self.checks.borrow();
        let cant_push: Vec<FirstConnectionsCantPush> = codes
            .iter()
            .zip(checks.iter())
            .filter_map(|(code, check)| Some((code, check.data()?)))
            .flat_map(|(code, check)| {
                let (name, login) = (service_name(code.service), &code.connection.account.login);
                cant_push_of(&check, &code.place.repositories, name, login)
                    .into_iter()
                    .map(|one| self.problem(one, code.service, &code.connection.id))
                    .collect::<Vec<_>>()
            })
            .collect();
        let walk = self.walking.cloned();
        // Nothing this window may connect, and nothing in the way: no card; but one walking stays till its walk ends, its
        // check shown.
        if walk.is_none()
            && offer.host.is_none()
            && offer.hosts.is_empty()
            && offer.trackers.is_empty()
            && cant_push.is_empty()
        {
            return None;
        }
        // Walking in to a code host, the card stays the code's as it connects, its check shown before Done.
        let host = match (&offer.host, &walk) {
            (Some(host), _) => Some(FirstConnectionsHost {
                service: kit(host.service),
                place: host.at.clone().map(Into::into),
            }),
            (None, Some(walk)) if hosts_code(walk.service) => Some(FirstConnectionsHost {
                service: kit(option(walk.service)),
                place: None,
            }),
            _ => None,
        };
        let (connects, hides) = (self.me.clone(), self.me.clone());
        let mut card = KitCard::new("first-connections")
            .cant_push(cant_push)
            .hosts(offer.hosts.into_iter().map(kit).collect())
            .trackers(offer.trackers.into_iter().map(kit).collect())
            .on_connect(move |id, _, _| {
                if let (Some(me), Some(service)) = (connects.upgrade(), service_named(id)) {
                    me.walk(service, None);
                }
            })
            .on_hide(move |_, _| {
                if let Some(me) = hides.upgrade() {
                    me.hidden.hide_card(&me.saved, &me.project_id);
                    me.scope.changed();
                }
            });
        if let Some(host) = host {
            card = card.host(host);
        }
        if let Some(walk) = walk {
            card = card.walk(self.walked(&walk));
        }
        Some(
            el(&PROJECT, "firstConnections")
                .element(card)
                .into_any_element(),
        )
    }

    /// Repositories a connection may not push to, its own connection signed in to again from there: never another
    /// server's of the same kind.
    fn problem(
        &self,
        one: CantPush,
        service: althar_contract::Service,
        connection: &str,
    ) -> FirstConnectionsCantPush {
        let (me, again) = (self.me.clone(), connection.to_owned());
        FirstConnectionsCantPush {
            id: format!("{connection} {}", one.names.join(" ")).into(),
            service: kit(option(service)),
            names: one.names.into_iter().map(Into::into).collect(),
            why: one.why.into(),
            on_connect_again: Some(Rc::new(move |_, _| {
                if let Some(me) = me.upgrade() {
                    me.walk(service, Some(again.clone()));
                }
            })),
        }
    }

    /// A service's walk in, in the card: the one Settings shows, from the card's left edge, with the way back to the
    /// card's rows on it too.
    fn walked(&self, walk: &Rc<Connect>) -> AnyElement {
        let home = workspace_name(self.workspace.id != HERE, None).name;
        let flow = connect_flow("first-walk", walk, &home, true, ConnectCardAlign::Start);
        let (steps, me) = (walk.clone(), self.me.clone());
        let back = LinkButton::new("first-back", text().back).on_click(move |_, _, _| {
            if !steps.back()
                && let Some(me) = me.upgrade()
            {
                me.end();
            }
        });
        el(&STYLES, "inCard")
            .element(flow)
            .element(back)
            .into_any_element()
    }
}
