//! Every workspace the app is connected to, by its id: how its connection stands, its connection's client, and once it
//! is opened its store. This computer's is one ([`HERE`]); each elsewhere is another, with a connection of its own. The
//! window shows whichever its place is on, and the shell's own parts read the same stores without it.
//!
//! What connects a workspace says how it stands (`set_standing`), takes its client as a connection opens
//! (`connected`), and opens its store once (`open`); whoever reads them hears each change (`subscribe`), on the thread
//! the app's stores run on.

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::Lane;
use althar_store::sync::{Driver, Options, Runtime, workspace_of};

use crate::api::Calls;
use crate::calls::{Commands, ContractCalls};
use crate::connected::Connected;
use crate::reads::FeedLink;
use crate::workspace::Workspace;

/// This computer's workspace, by the id the app keeps it by until it knows the workspace's own.
pub const HERE: &str = "here";

/// How a workspace's connection stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// Opening, its store not opened yet: the runtime starting, at the stage it last said where it said one.
    Opening {
        stage: Option<String>,
    },
    Connected,
    /// Its connection ended, as when the runtime restarts, and is being made again: its store shows what it held.
    Reconnecting,
    /// It didn't open, and why: the person may try again.
    Failed {
        reason: String,
    },
    /// Its connection dropped, and why, and isn't made again until the person asks, as a workspace elsewhere's isn't:
    /// its store shows what it held.
    Disconnected {
        reason: String,
    },
    /// It can't be served until the person does something about it.
    Stopped(Stop),
}

/// Why a workspace can't be served.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// Another Althar, or the command line, has its profile open: the person closes it and tries again.
    ProfileInUse { reason: String },
    /// An update couldn't move the store to its new shape: what stopped, where the copy from before it is as the
    /// person knows the place (from `~`), and what went wrong. Nothing of it runs.
    NotMoved {
        stopped: NotMoved,
        backup: Option<String>,
        reason: String,
    },
    /// A newer Althar moved its store on, which this one can't read: the version that opened it last, where one said.
    Newer { version: Option<String> },
    /// Its runtime kept stopping, and isn't started again: with its exit code, where it gave one.
    GaveUp { code: Option<i32> },
}

/// What stopped an update moving the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotMoved {
    /// A migration.
    Moving,
    /// The copy before it, so nothing was moved.
    Copying,
}

struct Entry {
    id: String,
    here: bool,
    standing: Standing,
    connected: Connected,
    /// Its store, once opened.
    workspace: Option<Rc<Workspace>>,
    /// Its store is being opened: it opens once.
    opening: bool,
}

/// What hears a workspace change: its id.
type Hears = Rc<dyn Fn(&str)>;

/// The workspaces the app is connected to.
#[derive(Default)]
pub struct Workspaces {
    entries: RefCell<Vec<Entry>>,
    listeners: RefCell<Vec<(u64, Hears)>>,
    next: RefCell<u64>,
}

impl Workspaces {
    pub fn new() -> Rc<Workspaces> {
        Rc::new(Workspaces::default())
    }

    /// Adds a workspace to connect, opening: its connection, which what connects it takes clients into. One added
    /// already keeps what it has.
    pub fn add(&self, id: &str, here: bool) -> Connected {
        let connected = {
            let mut entries = self.entries.borrow_mut();
            if let Some(entry) = entries.iter().find(|entry| entry.id == id) {
                return entry.connected.clone();
            }
            let connected = Connected::default();
            entries.push(Entry {
                id: id.to_owned(),
                here,
                standing: Standing::Opening { stage: None },
                connected: connected.clone(),
                workspace: None,
                opening: false,
            });
            connected
        };
        self.tell(id);
        connected
    }

    /// Every workspace's id, in the order each was added.
    pub fn ids(&self) -> Vec<String> {
        self.entries
            .borrow()
            .iter()
            .map(|entry| entry.id.clone())
            .collect()
    }

    /// This computer's workspace's id, where it is among them.
    pub fn here(&self) -> Option<String> {
        self.entries
            .borrow()
            .iter()
            .find(|entry| entry.here)
            .map(|entry| entry.id.clone())
    }

    pub fn standing(&self, id: &str) -> Option<Standing> {
        self.with(id, |entry| entry.standing.clone())
    }

    /// Says how a workspace's connection stands, and tells whoever listens where that changed it. Connected again, what
    /// a screen shows as failed is read again: it failed for want of the connection, and nothing else would say so.
    pub fn set_standing(&self, id: &str, standing: Standing) {
        let changed = self
            .with_mut(id, |entry| {
                let changed = entry.standing != standing;
                entry.standing = standing;
                changed
            })
            .unwrap_or(false);
        if !changed {
            return;
        }
        if self.standing(id) == Some(Standing::Connected)
            && let Some(workspace) = self.workspace(id)
        {
            workspace.reads().refetch_failed(Lane::Immediate);
        }
        self.tell(id);
    }

    /// Its connection, which holds the client of the connection open.
    pub fn connected(&self, id: &str) -> Option<Connected> {
        self.with(id, |entry| entry.connected.clone())
    }

    /// Its store, once opened.
    pub fn workspace(&self, id: &str) -> Option<Rc<Workspace>> {
        self.with(id, |entry| entry.workspace.clone()).flatten()
    }

    /// Whether its store is opened, or being opened.
    pub fn opened(&self, id: &str) -> bool {
        self.with(id, |entry| entry.workspace.is_some() || entry.opening)
            .unwrap_or(false)
    }

    /// Opens a workspace's store, once however often it is asked: what the store kept shows, and it watches the
    /// workspace's feed through its connection, reading again and watching again each time a connection opens. Its
    /// commands are tried a second time only on this computer's runtime. None where it isn't added, or is opened
    /// already, or is being.
    pub async fn open(
        self: &Rc<Self>,
        id: &str,
        runtime: Runtime,
        options: Options,
    ) -> Option<Rc<Workspace>> {
        let (connected, here) = self.with_mut(id, |entry| {
            if entry.workspace.is_some() || entry.opening {
                return None;
            }
            entry.opening = true;
            Some((entry.connected.clone(), entry.here))
        })??;
        let link = FeedLink::new();
        let calls = ContractCalls {
            connected: connected.clone(),
            feed: link.clone(),
        };
        let clock = runtime.clock.clone();
        let driver = Driver::open(workspace_of(calls), runtime.clone(), options).await;
        let commands = Commands {
            connected: connected.clone(),
            clock,
            retry: here,
        };
        let workspace = Rc::new(Workspace::new(
            id,
            driver,
            commands,
            Calls::connected(connected.clone()),
            runtime,
        ));
        link.set(workspace.feed().clone());
        workspace.follow_live(connected);
        self.with_mut(id, |entry| {
            entry.opening = false;
            entry.workspace = Some(workspace.clone());
        })?;
        self.tell(id);
        Some(workspace)
    }

    /// Hears each change to a workspace, by its id: its standing, its store opened, or it being added. Told after the
    /// change, with nothing borrowed, so it may read them.
    pub fn subscribe(&self, hears: impl Fn(&str) + 'static) -> u64 {
        let mut next = self.next.borrow_mut();
        *next += 1;
        self.listeners.borrow_mut().push((*next, Rc::new(hears)));
        *next
    }

    pub fn unsubscribe(&self, id: u64) {
        self.listeners.borrow_mut().retain(|(one, _)| *one != id);
    }

    fn tell(&self, id: &str) {
        let listeners: Vec<Hears> = self
            .listeners
            .borrow()
            .iter()
            .map(|(_, hears)| hears.clone())
            .collect();
        for hears in listeners {
            hears(id);
        }
    }

    fn with<T>(&self, id: &str, read: impl FnOnce(&Entry) -> T) -> Option<T> {
        self.entries
            .borrow()
            .iter()
            .find(|entry| entry.id == id)
            .map(read)
    }

    fn with_mut<T>(&self, id: &str, change: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        self.entries
            .borrow_mut()
            .iter_mut()
            .find(|entry| entry.id == id)
            .map(change)
    }
}
