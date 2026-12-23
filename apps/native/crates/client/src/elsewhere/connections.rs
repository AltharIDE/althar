//! The connections to workspaces elsewhere (Electron's `main/workspaces/main.ts`, its `connect` and Reconnect): one for
//! each saved workspace a window follows, however many windows follow it, made in this process over the contract's
//! transports and kept as long as a window follows it. Each is one of [`Workspaces`](crate::Workspaces), by its saved
//! id, so the window shows a place on it as it stands and its store is opened once, on its first connection.
//!
//! - Following a workspace (`follow`) puts a window on it ([`Controller::register`]) and connects it where it isn't
//!   already; a window that follows one connected already is told so at once.
//! - A connection is an attempt: every window on the workspace begins it, and only that attempt may say it connected
//!   or dropped. A workspace paired over HTTPS signs in with its device's key; one over SSH as the person where the
//!   workspace took this window's key as its owner's, else as the SSH account's socket. Who the workspace says it took
//!   the connection for is checked for each window ([`Controller::connected`]): one that isn't what was asked for is
//!   dropped.
//! - While it connects, the window says so; one that didn't open says why, with Try again. One that drops keeps its
//!   screens as they were, saying it's disconnected and why, with Reconnect: as in Electron, it isn't made again by
//!   itself, but as the person asks (`reconnect`), or as Althar's account goes off and a workspace dialed through the
//!   relay is dialed at its own address alone (`relays_off`).
//! - The last window that follows a workspace closing closes its connection (`closed`); its store stays, showing what
//!   it held, for a window that follows it again.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use althar_contract::{ApiError, ClientIdentity};
use althar_store::sync::{Options as StoreOptions, Runtime};
use althar_words::words;
use futures_lite::future::BoxedLocal;

use super::cancel::Cancel;
use super::controller::FORGOTTEN_FOR;
use super::controller::{Controller, Owner};
use super::dialing::{RelayedDials, dialed};
use super::model::{Reach, RemoteWorkspace, WindowWorkspace};
use super::ports::{Dial, Keys, Link, Restore, Transports};
use crate::connected::Answers;
use crate::errors::Failed;
use crate::workspaces::{Standing, Workspaces};

/// Opens a page in the person's browser: why it couldn't, where it didn't open.
pub type OpenPage = Rc<dyn Fn(&str) -> BoxedLocal<Result<(), String>>>;

/// What the connections are made with.
pub struct Options {
    pub controller: Rc<Controller>,
    pub workspaces: Rc<Workspaces>,
    pub transports: Rc<dyn Transports>,
    pub keys: Rc<dyn Keys>,
    /// Whether the person's Althar account is on, so a paired workspace is dialed through its relay too.
    pub relayed: Rc<dyn Fn() -> bool>,
    /// What each workspace's store runs on.
    pub runtime: Runtime,
    /// Opens a page in the person's browser: a security key's confirmation.
    pub open_page: OpenPage,
    /// How each workspace's store is opened.
    pub store: Rc<dyn Fn() -> StoreOptions>,
}

/// A workspace's connection, as it stands.
#[derive(Default)]
struct Live {
    /// The attempt current, numbered as its connection's launch.
    launch: u32,
    /// What the workspace said it took the attempt for, once it did, and the owner's device it signed in as, where it
    /// was the person.
    identity: Option<ClientIdentity>,
    owner_device: Option<String>,
    /// Each window's number for the attempt current.
    generations: HashMap<Owner, u64>,
}

/// The connections to workspaces elsewhere.
pub struct Connections {
    pub(super) options: Options,
    /// The confirmations open in the browser, by the workspace each is for.
    pub(super) approvals: RefCell<HashMap<String, Cancel>>,
    live: RefCell<HashMap<String, Live>>,
    dials: RelayedDials,
    launches: Cell<u32>,
    /// The keys of paired workspaces forgotten a moment ago, by their saved ids, with what puts each back, until when.
    forgotten_keys: RefCell<HashMap<String, (Restore, u64)>>,
}

/// Why a connection didn't open, in the words the window shows.
fn words_of(error: &ApiError) -> String {
    Failed::of(Box::new(error.clone())).words()
}

impl Connections {
    pub fn new(options: Options) -> Rc<Connections> {
        Rc::new(Connections {
            options,
            approvals: RefCell::default(),
            live: RefCell::new(HashMap::new()),
            dials: RelayedDials::default(),
            launches: Cell::new(0),
            forgotten_keys: RefCell::new(HashMap::new()),
        })
    }

    pub fn controller(&self) -> &Rc<Controller> {
        &self.options.controller
    }

    /// A window follows a workspace: this computer's, or a saved one, connected where it isn't already.
    pub fn follow(self: &Rc<Self>, owner: Owner, workspace: WindowWorkspace) -> Result<(), String> {
        let saved = workspace.workspace().cloned();
        self.options.controller.register(owner, workspace)?;
        let Some(saved) = saved else {
            return Ok(());
        };
        self.options.workspaces.add(&saved.id, false);
        let joined = {
            let mut live = self.live.borrow_mut();
            let entry = live.entry(saved.id.clone()).or_default();
            (entry.launch != 0).then(|| (entry.identity.clone(), entry.owner_device.clone()))
        };
        match joined {
            // Connected, or connecting: the window joins the attempt current.
            Some(heard) => self.join(owner, &saved.id, heard),
            None => self.connect(&saved.id),
        }
        Ok(())
    }

    /// A window joins the attempt current: told at once where it connected.
    fn join(&self, owner: Owner, id: &str, heard: (Option<ClientIdentity>, Option<String>)) {
        let Ok(begun) = self.options.controller.begin(owner) else {
            return;
        };
        if let Some(live) = self.live.borrow_mut().get_mut(id) {
            live.generations.insert(owner, begun.generation);
        }
        let connected = self
            .options
            .workspaces
            .connected(id)
            .is_some_and(|link| link.is_open());
        if let (Some(identity), true) = (heard.0, connected) {
            let _ = self.options.controller.connected(
                owner,
                begun.generation,
                &identity,
                heard.1.as_deref(),
            );
        } else if self
            .options
            .workspaces
            .standing(id)
            .is_some_and(|standing| {
                matches!(
                    standing,
                    Standing::Failed { .. } | Standing::Disconnected { .. }
                )
            })
        {
            let problem = match self.options.workspaces.standing(id) {
                Some(Standing::Failed { reason } | Standing::Disconnected { reason }) => {
                    Some(reason)
                }
                _ => None,
            };
            self.options
                .controller
                .disconnected(owner, begun.generation, problem);
        }
    }

    /// The person asks to connect a window's workspace again (Reconnect, Try again): every window on it begins again.
    pub fn reconnect(self: &Rc<Self>, id: &str) {
        if self.live.borrow().contains_key(id) {
            self.connect(id);
        }
    }

    /// Althar's account went off: every workspace dialed through its relay too is dialed again at its own address alone.
    pub fn relays_off(self: &Rc<Self>) {
        for id in self.dials.take() {
            self.reconnect(&id);
        }
    }

    /// A window closed, or went to another workspace: the last on a workspace closes its connection.
    pub fn closed(&self, owner: Owner) {
        let on = self
            .options
            .controller
            .state(owner)
            .current
            .workspace()
            .map(|one| one.id.clone());
        self.options.controller.closed(owner);
        let Some(id) = on else { return };
        if !self.options.controller.owners_on(&id).is_empty() {
            if let Some(live) = self.live.borrow_mut().get_mut(&id) {
                live.generations.remove(&owner);
            }
            return;
        }
        self.live.borrow_mut().remove(&id);
        self.give_up_approval(&id);
        if let Some(link) = self.options.workspaces.connected(&id) {
            link.close();
        }
    }

    /// Forgets a saved workspace, from a window, and a paired one's key with it: kept a moment, so Undo puts the key
    /// back where it puts the workspace. Where the key can't be forgotten, the workspace is put back.
    pub async fn forget(&self, owner: Owner, id: &serde_json::Value) -> Result<(), String> {
        let controller = &self.options.controller;
        let paired = id.as_str().is_some_and(|id| {
            controller
                .list()
                .map(|saved| {
                    saved
                        .iter()
                        .any(|one| one.id == id && one.https().is_some())
                })
                .unwrap_or(false)
        });
        controller.forget(owner, id)?;
        let Some(id) = id.as_str().filter(|_| paired) else {
            return Ok(());
        };
        match self.options.keys.forget(id).await {
            Ok(Some(restore)) => {
                let until = self.options.runtime.clock.now() + FORGOTTEN_FOR as u64;
                self.forgotten_keys
                    .borrow_mut()
                    .insert(id.to_owned(), (restore, until));
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(why) => {
                let _ = controller.restore(owner, &serde_json::Value::String(id.to_owned()));
                Err(why)
            }
        }
    }

    /// Undo: a workspace forgotten a moment ago, back where it was, its key first where it had one.
    pub async fn restore(&self, owner: Owner, id: &serde_json::Value) -> Result<(), String> {
        let now = self.options.runtime.clock.now();
        let held = id.as_str().and_then(|id| {
            let mut kept = self.forgotten_keys.borrow_mut();
            kept.retain(|_, (_, until)| *until > now);
            kept.remove(id)
        });
        if let Some((restore, _)) = held {
            restore().await?;
        }
        self.options.controller.restore(owner, id)
    }

    /// The app closes: no connection is made again, and every one held goes.
    pub fn close(&self) {
        self.options.controller.stopping();
        let live: Vec<String> = self.live.borrow_mut().drain().map(|(id, _)| id).collect();
        for id in live {
            self.give_up_approval(&id);
            if let Some(link) = self.options.workspaces.connected(&id) {
                link.close();
            }
        }
    }

    /// Starts an attempt at a workspace's connection, for every window on it.
    fn connect(self: &Rc<Self>, id: &str) {
        self.give_up_approval(id);
        let launch = self.launches.get() + 1;
        self.launches.set(launch);
        let owners = self.options.controller.owners_on(id);
        let mut generations = HashMap::new();
        let mut workspace = None;
        for owner in owners {
            if let Ok(begun) = self.options.controller.begin(owner) {
                generations.insert(owner, begun.generation);
                workspace = Some(begun.workspace);
            }
        }
        let Some(workspace) = workspace else {
            self.live.borrow_mut().remove(id);
            return;
        };
        self.live.borrow_mut().insert(
            id.to_owned(),
            Live {
                launch,
                identity: None,
                owner_device: None,
                generations,
            },
        );
        let workspaces = &self.options.workspaces;
        if let Some(link) = workspaces.connected(id) {
            link.launched(launch);
            // A paired workspace takes a permission's answer from the page the person confirms it on.
            let this = Rc::downgrade(self);
            let on = id.to_owned();
            link.set_answers(workspace.https().map(|_| -> Answers {
                Rc::new(move |answer| {
                    let answering =
                        (this.upgrade()).map(|this| this.answer_permission(&on, answer));
                    Box::pin(async move {
                        match answering {
                            Some(answering) => answering.await.map_err(|why| Failed::said(&why)),
                            None => Err(Failed::not_sent()),
                        }
                    })
                })
            }));
        }
        workspaces.set_standing(
            id,
            // Its screens stay under a first try; one after a refusal, said on the whole window, is said there too.
            match workspaces.standing(id) {
                Some(Standing::Failed { .. }) => Standing::Opening { stage: None },
                _ if workspaces.opened(id) => Standing::Reconnecting,
                _ => Standing::Opening { stage: None },
            },
        );
        let this = self.clone();
        let id = id.to_owned();
        self.options.runtime.spawn.spawn(Box::pin(async move {
            let opened = this.open(&id, launch, &workspace).await;
            this.opened(&id, launch, opened).await;
        }));
    }

    fn current(&self, id: &str, launch: u32) -> bool {
        self.live
            .borrow()
            .get(id)
            .is_some_and(|live| live.launch == launch)
    }

    /// Dials a workspace as it's reached, signing in as it should.
    async fn open(
        &self,
        id: &str,
        launch: u32,
        workspace: &RemoteWorkspace,
    ) -> Result<(Link, Option<String>), String> {
        let unopened = || {
            words()
                .main
                .app
                .workspace_connections
                .could_not_start
                .to_owned()
        };
        let dial = match &workspace.reach {
            Reach::Https { .. } => {
                let signer = self
                    .options
                    .keys
                    .device(&workspace.id)
                    .await
                    .map_err(|_| unopened())?;
                let target = dialed(workspace, (self.options.relayed)());
                self.dials.dialed(id, &target);
                let Reach::Https { https } = target.reach else {
                    return Err(unopened());
                };
                Dial::Https {
                    target: https,
                    signer,
                }
            }
            // Over SSH, as the person where the workspace took this window as its owner; else as the SSH account's
            // socket.
            Reach::Ssh { ssh } => Dial::Ssh {
                target: ssh.clone(),
                workspace_id: workspace.workspace_id.clone(),
                owner: self.options.keys.owner(&workspace.workspace_id).await,
            },
            Reach::Wsl { wsl } => Dial::Wsl {
                target: wsl.clone(),
                workspace_id: workspace.workspace_id.clone(),
            },
        };
        let owner_device = match &dial {
            Dial::Ssh { owner, .. } => owner.as_ref().map(|owner| owner.device_id.clone()),
            _ => None,
        };
        if !self.current(id, launch) {
            return Err(words().main.app.workspace_process.cancelled.to_owned());
        }
        let link = self
            .options
            .transports
            .open(dial)
            .await
            .map_err(|error| words_of(&error))?;
        Ok((link, owner_device))
    }

    /// What an attempt opened: taken where it is still current and the workspace said who every window asked for, and
    /// heard until it ends.
    async fn opened(
        self: &Rc<Self>,
        id: &str,
        launch: u32,
        opened: Result<(Link, Option<String>), String>,
    ) {
        if !self.current(id, launch) {
            return;
        }
        let (link, owner_device) = match opened {
            Ok(opened) => opened,
            Err(reason) => {
                self.failed(id, launch, reason, false);
                return;
            }
        };
        let Link {
            client,
            identity,
            relays,
            ended,
        } = link;
        let generations: Vec<(Owner, u64)> = self
            .live
            .borrow()
            .get(id)
            .map(|live| {
                live.generations
                    .iter()
                    .map(|(owner, generation)| (*owner, *generation))
                    .collect()
            })
            .unwrap_or_default();
        for (owner, generation) in generations {
            if let Err(unexpected) = self.options.controller.connected(
                owner,
                generation,
                &identity,
                owner_device.as_deref(),
            ) {
                // Dropped as it goes: the client closes its connection.
                self.failed(id, launch, unexpected, false);
                return;
            }
        }
        // Kept with it as it says them: one paired before its relay was on is reached from anywhere next time.
        if let Some(relays) = relays {
            let _ = self.options.controller.relayed(id, &relays);
        }
        let workspaces = self.options.workspaces.clone();
        let Some(number) = workspaces
            .connected(id)
            .and_then(|link| link.take(launch, client))
        else {
            return;
        };
        if let Some(live) = self.live.borrow_mut().get_mut(id) {
            live.identity = Some(identity);
            live.owner_device = owner_device;
        }
        workspaces.set_standing(id, Standing::Connected);
        if !workspaces.opened(id) {
            let this = self.clone();
            let id = id.to_owned();
            self.options.runtime.spawn.spawn(Box::pin(async move {
                let runtime = this.options.runtime.clone();
                let options = (this.options.store)();
                this.options.workspaces.open(&id, runtime, options).await;
            }));
        }
        ended.await;
        if workspaces
            .connected(id)
            .is_some_and(|link| link.ended(number))
            && self.current(id, launch)
        {
            self.failed(
                id,
                launch,
                words().main.app.workspace_process.closed.to_owned(),
                true,
            );
        }
    }

    /// An attempt didn't open, or its connection ended: every window on it says why, over the whole of it where the
    /// attempt didn't open, as the person asked for it, and beside its screens where the connection ended by itself.
    fn failed(&self, id: &str, launch: u32, reason: String, dropped: bool) {
        let generations: Vec<(Owner, u64)> = {
            let mut live = self.live.borrow_mut();
            let Some(live) = live.get_mut(id).filter(|live| live.launch == launch) else {
                return;
            };
            live.identity = None;
            self.give_up_approval(id);
            live.generations
                .iter()
                .map(|(owner, generation)| (*owner, *generation))
                .collect()
        };
        for (owner, generation) in generations {
            self.options
                .controller
                .disconnected(owner, generation, Some(reason.clone()));
        }
        self.options.workspaces.set_standing(
            id,
            if dropped {
                Standing::Disconnected { reason }
            } else {
                Standing::Failed { reason }
            },
        );
    }
}
