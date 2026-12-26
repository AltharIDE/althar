//! The connections view model (the renderer's `features/connections/useConnections.ts`): the code hosts and trackers on
//! this computer, and disconnecting one, gone from the list at once until a read without it lands, and back, saying why,
//! where it stays. Connecting is a walk of its own, which the list opens.

use std::rc::Rc;

use althar_client::reads::{Reads, Watch, keys};
use althar_client::{Pressed, Presses, Workspace, command_id};
use althar_contract::{ConnectionList, DisconnectPayload, HeardConnectionSummary, Lane, calls};

use crate::data::gone_at_once::GoneAtOnce;
use crate::model::{Scope, State};

pub struct ConnectionsModel {
    workspace: Rc<Workspace>,
    list: Watch<ConnectionList>,
    gone: Rc<GoneAtOnce>,
    failed: State<Option<String>>,
    presses: Presses,
}

fn id_of(one: &HeardConnectionSummary) -> String {
    match one {
        HeardConnectionSummary::ConnectionSummary(one) => one.id.clone(),
        // One this client doesn't know is never removed from here.
        _ => String::new(),
    }
}

impl ConnectionsModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope, shown: bool) -> Rc<ConnectionsModel> {
        let told = scope.clone();
        Rc::new(ConnectionsModel {
            // Read again when a connection changes, as the window hears it.
            list: workspace
                .reads()
                .watch(&keys::connections(), shown, move || told.changed()),
            gone: Rc::new(GoneAtOnce::new()),
            failed: State::new(None, scope),
            presses: Presses::new(),
            workspace,
        })
    }

    /// What is connected and can be, without what was just disconnected; none until read.
    pub fn list(&self) -> Option<ConnectionList> {
        let list = self.list.data()?;
        Some(ConnectionList {
            connections: self
                .gone
                .shown(Some(&list.connections), id_of)
                .unwrap_or_default(),
            ..(*list).clone()
        })
    }

    /// The workspace's reads, for a first read that failed to be tried again.
    pub fn reads(&self) -> &Reads {
        self.workspace.reads()
    }

    pub fn error(&self) -> Option<String> {
        self.failed
            .cloned()
            .or_else(|| self.list.failed().map(|failed| failed.words()))
    }

    pub fn set_shown(&self, shown: bool) {
        self.list.set_shown(shown);
    }

    pub fn disconnect(&self, connection_id: &str) {
        let id = connection_id.to_owned();
        let send = self
            .workspace
            .calls()
            .call::<calls::Disconnect>(DisconnectPayload {
                command_id: command_id(),
                connection_id: id.clone(),
                ..Default::default()
            });
        let (gone, failed) = (self.gone.clone(), self.failed.clone());
        let (hidden, shown) = (id.clone(), self.failed.clone());
        let hiding = self.gone.clone();
        let reads = self.workspace.reads().clone();
        let pressed = Pressed::new(
            move |_| {
                hiding.hide(&[hidden]);
                shown.set(None);
            },
            send,
            move |why, _| {
                gone.back(&id);
                failed.set(Some(why.words()));
            },
        )
        .kept(move |(), _| reads.refetch(&keys::connections().key, Lane::Immediate));
        self.presses
            .press(self.workspace.runtime().spawn.as_ref(), pressed);
    }
}
