//! The agents the person connects themselves (`AgentCatalogSection.tsx`): the registry's, and commands saved from it or
//! written by hand. A change stays shown until a read at the revision it was kept at arrives: an older read can't undo
//! a press.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::wire::Float;
use althar_contract::{
    AcpCatalog, AcpConnection, AcpSavedConnection, AcpSavedConnectionState, Call,
    CheckAcpConnectionPayload, GetAgentCatalogPayload, Lane, RemoveAcpConnectionPayload,
    SaveAcpConnectionPayload, calls,
};
use futures_lite::future::BoxedLocal;
use indexmap::IndexMap;

use crate::features::start::model::StartModel;
use crate::model::{Scope, State, Task};

/// How often it is read again while something of it is under way, in milliseconds.
const EVERY: u64 = 1_000;

/// A command that works, by its id, and the version its check found.
type Ready = (String, Option<String>);

/// A command changed here: what it is now, none where it was removed, until a read at its revision.
struct Pending {
    value: Option<AcpSavedConnection>,
    revision: Option<Float>,
    token: u64,
}

#[derive(Default)]
struct Inner {
    pending: IndexMap<String, Pending>,
    error: Option<String>,
    saving: bool,
    refreshing: bool,
    tokens: u64,
}

pub struct AgentCatalogModel {
    workspace: Rc<Workspace>,
    start: Rc<StartModel>,
    watch: Watch<AcpCatalog>,
    /// The latest by its revision, whatever order the reads came in.
    newest: RefCell<Option<Rc<AcpCatalog>>>,
    /// Those that work, as last read: one more, or another version, has the agents looked at again.
    ready: RefCell<Option<Vec<Ready>>>,
    state: State<Inner>,
    polling: RefCell<Option<Task>>,
    shown: Cell<bool>,
    scope: Scope,
}

impl AgentCatalogModel {
    /// None where the workspace doesn't show its catalog to this window, as another computer's doesn't.
    pub fn new(start: Rc<StartModel>, scope: &Scope) -> Option<Rc<AgentCatalogModel>> {
        let workspace = start.workspace().clone();
        if !workspace
            .calls()
            .can_call(calls::GetAgentCatalog::RULES.tag)
        {
            return None;
        }
        let told = scope.clone();
        let read = keys::agent_catalog();
        let watch = (workspace.reads()).watch(&read, true, move || told.changed());
        // Read again as it opens, whatever was last read.
        workspace.reads().refetch(&read.key, Lane::Immediate);
        Some(Rc::new(AgentCatalogModel {
            watch,
            workspace,
            start,
            newest: RefCell::default(),
            ready: RefCell::default(),
            state: State::new(Inner::default(), scope),
            polling: RefCell::default(),
            shown: Cell::new(true),
            scope: scope.clone(),
        }))
    }

    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
        self.watch.set_shown(shown);
        self.look();
    }

    fn take(&self, next: Rc<AcpCatalog>) -> Rc<AcpCatalog> {
        let mut newest = self.newest.borrow_mut();
        match &*newest {
            Some(newest) if newest.revision > next.revision => newest.clone(),
            _ => newest.insert(next).clone(),
        }
    }

    /// None until it is read.
    pub fn catalog(&self) -> Option<Rc<AcpCatalog>> {
        match self.watch.data() {
            Some(read) => Some(self.take(read)),
            None => self.newest.borrow().clone(),
        }
    }

    /// What a read brings with it: changes it holds are let go, an agent that works now is looked at with the others,
    /// and while something is under way it is read again each second. The section draws.
    pub fn look(&self) {
        let catalog = self.catalog();
        if let Some(catalog) = &catalog {
            self.state.quietly(|state| {
                (state.pending)
                    .retain(|_, one| one.revision.is_none_or(|kept| catalog.revision < kept));
            });
            let ready: Vec<Ready> = (catalog.connections.iter())
                .filter(|one| one.state == AcpSavedConnectionState::Ready)
                .map(|one| (one.connection.id.clone(), one.version.clone()))
                .collect();
            let was = self.ready.replace(Some(ready.clone()));
            if was.is_some_and(|was| was != ready) {
                self.start.recheck();
            }
        }
        let busy = self.state.read(|state| !state.pending.is_empty())
            || catalog.is_some_and(|catalog| {
                let checking =
                    |one: &AcpSavedConnection| one.state == AcpSavedConnectionState::Checking;
                catalog.refreshing || catalog.connections.iter().any(checking)
            });
        let mut polling = self.polling.borrow_mut();
        if !(busy && self.shown.get()) {
            *polling = None;
        } else if polling.is_none() {
            let (scope, reads) = (self.scope.clone(), self.workspace.reads().clone());
            *polling = Some(self.scope.spawn(async move {
                loop {
                    scope.sleep(EVERY).await;
                    reads.refetch(&keys::agent_catalog().key, Lane::Background);
                }
            }));
        }
    }

    /// The saved commands, as the last press left them.
    pub fn connections(&self) -> Vec<AcpSavedConnection> {
        let catalog = self.catalog();
        let revision = catalog.as_ref().map(|catalog| catalog.revision);
        let mut connections: IndexMap<String, AcpSavedConnection> = (catalog.iter())
            .flat_map(|catalog| catalog.connections.iter())
            .map(|one| (one.connection.id.clone(), one.clone()))
            .collect();
        self.state.read(|state| {
            for (id, change) in &state.pending {
                let held = (change.revision.zip(revision)).is_some_and(|(kept, read)| read >= kept);
                match &change.value {
                    _ if held => {}
                    Some(value) => {
                        connections.insert(id.clone(), value.clone());
                    }
                    None => {
                        connections.shift_remove(id);
                    }
                }
            }
        });
        connections.into_values().collect()
    }

    pub fn saving(&self) -> bool {
        self.state.read(|state| state.saving)
    }

    pub fn refreshing(&self) -> bool {
        self.state.read(|state| state.refreshing)
            || self.catalog().is_some_and(|catalog| catalog.refreshing)
    }

    pub fn error(&self) -> Option<String> {
        (self.state.read(|state| state.error.clone()))
            .or_else(|| self.watch.failed().map(|failed| failed.words()))
    }

    /// Shows a command's change at once, and holds it to the revision the workspace kept it at; one it didn't keep goes
    /// back, with why.
    fn change(
        &self,
        id: &str,
        value: Option<AcpSavedConnection>,
        sent: BoxedLocal<Result<Float, Failed>>,
        done: impl FnOnce() + 'static,
    ) {
        let token = self.state.update(|state| {
            state.error = None;
            state.tokens += 1;
            let token = state.tokens;
            let change = Pending {
                value,
                revision: None,
                token,
            };
            state.pending.insert(id.to_owned(), change);
            token
        });
        self.look();
        let (state, reads, id) = (
            self.state.clone(),
            self.workspace.reads().clone(),
            id.to_owned(),
        );
        self.scope.detach(async move {
            let kept = sent.await;
            state.update(|state| {
                state.saving = false;
                let mine = (state.pending.get_mut(&id)).filter(|one| one.token == token);
                match &kept {
                    Ok(revision) => {
                        if let Some(mine) = mine {
                            mine.revision = Some(*revision);
                        }
                    }
                    Err(why) => {
                        if mine.is_some() {
                            state.pending.shift_remove(&id);
                        }
                        state.error = Some(why.words());
                    }
                }
            });
            if kept.is_ok() {
                done();
                reads.refetch(&keys::agent_catalog().key, Lane::Immediate);
            }
        });
    }

    /// Saves a command; `done` once it is kept, which closes its form.
    pub fn save(&self, connection: AcpConnection, done: impl FnOnce() + 'static) {
        self.state.update(|state| state.saving = true);
        let id = connection.id.clone();
        let shown = AcpSavedConnection {
            connection: connection.clone(),
            reason: None,
            state: AcpSavedConnectionState::Unchecked,
            version: None,
            extra: Default::default(),
        };
        let sent =
            (self.workspace.calls()).call::<calls::SaveAcpConnection>(SaveAcpConnectionPayload {
                command_id: command_id(),
                connection,
                extra: Default::default(),
            });
        self.change(&id, Some(shown), sent, done);
    }

    pub fn check(&self, id: &str) {
        let connections = self.connections();
        let Some(now) = (connections.into_iter()).find(|one| one.connection.id == id) else {
            return;
        };
        let checking = AcpSavedConnection {
            state: AcpSavedConnectionState::Checking,
            reason: None,
            version: None,
            ..now
        };
        let sent =
            (self.workspace.calls()).call::<calls::CheckAcpConnection>(CheckAcpConnectionPayload {
                agent_id: id.to_owned(),
                command_id: command_id(),
                extra: Default::default(),
            });
        self.change(id, Some(checking), sent, || {});
    }

    pub fn remove(&self, id: &str) {
        let sent = (self.workspace.calls()).call::<calls::RemoveAcpConnection>(
            RemoveAcpConnectionPayload {
                agent_id: id.to_owned(),
                command_id: command_id(),
                extra: Default::default(),
            },
        );
        self.change(id, None, sent, || {});
    }

    /// Reads the registry itself again.
    pub fn refresh(self: &Rc<Self>) {
        self.state
            .update(|state| (state.refreshing, state.error) = (true, None));
        let asked =
            (self.workspace.calls()).call::<calls::GetAgentCatalog>(GetAgentCatalogPayload {
                refresh: Some(true),
                extra: Default::default(),
            });
        let model = Rc::downgrade(self);
        self.scope.detach(async move {
            let read = asked.await;
            let Some(model) = model.upgrade() else {
                return;
            };
            if let Ok(next) = &read {
                model.take(Rc::new(next.clone()));
                let key = keys::agent_catalog().key;
                model.workspace.reads().refetch(&key, Lane::Immediate);
            }
            model.state.update(|state| {
                state.refreshing = false;
                state.error = read.err().map(|why| why.words());
            });
        });
    }
}
