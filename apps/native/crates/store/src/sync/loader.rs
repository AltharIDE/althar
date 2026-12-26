//! Collections read as screens need them, gathered: what is asked within a moment of the first goes in one call, as
//! many as a call takes (`COLLECTIONS_AT_ONCE`), so a screen that holds a board, its settled cards and a thread asks
//! the workspace once. What is asked again while it is read waits for that read, and isn't asked twice. Each answer goes
//! in the store whole, then whoever asked is told.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;

use indexmap::IndexMap;

use super::runtime::Clock;
use super::tasks::{Signal, Tasks};
use super::workspace::Workspace;
use crate::store::{Need, Store, Want};
use crate::wire::{COLLECTIONS_AT_ONCE, CollectionAsk, CollectionKey, Since};

/// How long what is asked is gathered for, from the first ask, in milliseconds.
pub const GATHER: u64 = 20;

/// How many members a page of each kind of collection reads, where the client says: as many as its screens draw at
/// once. A kind it doesn't name reads as many as the workspace reads where none is said (`COLLECTION_PAGE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pages {
    pub items: Option<i64>,
    pub open: Option<i64>,
    pub settled: Option<i64>,
    pub projects: Option<i64>,
}

impl Pages {
    fn of(&self, key: &CollectionKey) -> Option<i64> {
        match key {
            CollectionKey::Items { .. } => self.items,
            CollectionKey::Open { .. } => self.open,
            CollectionKey::Settled { .. } => self.settled,
            CollectionKey::Projects => self.projects,
        }
    }
}

/// A need as the workspace is asked it: its newest part and each older page as many as its kind's page holds (`Pages`).
pub fn ask_of(need: &Need, pages: &Pages) -> CollectionAsk {
    let key = need.key.clone();
    match &need.want {
        Want::Since { cursor, version } => CollectionAsk {
            key,
            limit: None,
            before: None,
            since: Some(Since {
                cursor: *cursor,
                version: *version,
            }),
        },
        Want::Newest => CollectionAsk {
            limit: pages.of(&key),
            key,
            before: None,
            since: None,
        },
        Want::Older { before } => CollectionAsk {
            limit: pages.of(&key),
            key,
            before: Some(before.clone()),
            since: None,
        },
    }
}

/// One need of a collection at once: its newest part, or what moved in it, and each older page apart.
fn slot_of(need: &Need) -> String {
    match &need.want {
        Want::Older { before } => {
            format!(
                "{} {}",
                need.key.name(),
                serde_json::to_string(before).unwrap_or_default()
            )
        }
        _ => need.key.name(),
    }
}

/// Why a read didn't land: the workspace couldn't answer, or the store stopped before it did.
#[derive(Clone, Debug, PartialEq)]
pub enum ReadFailed<E> {
    Workspace(E),
    Stopped,
}

/// Whether it gathers what is asked, waiting out the moment, and whether it reads: what a test waits out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Busy {
    pub gathering: bool,
    pub reading: bool,
}

type Read<E> = Rc<Signal<Result<(), ReadFailed<E>>>>;

/// A need gathered or under way, and the read whoever asked for it waits on.
struct Waiting<E> {
    need: Need,
    read: Read<E>,
}

impl<E> Clone for Waiting<E> {
    fn clone(&self) -> Self {
        Waiting {
            need: self.need.clone(),
            read: self.read.clone(),
        }
    }
}

struct State<E> {
    /// What waits to be asked, by slot, and the read it waits for.
    gathered: IndexMap<String, Waiting<E>>,
    /// Whether the moment is waited out before what is gathered is asked.
    gathering: bool,
    /// What is being read, by slot.
    reading: HashMap<String, Read<E>>,
}

/// Hears each read once it is in the store: what it asked, when (`Store::mark`), and whether it failed.
pub type After = Box<dyn Fn(Vec<Need>, i64, bool)>;

struct Inner<W: Workspace> {
    workspace: Rc<W>,
    store: Rc<RefCell<Store>>,
    clock: Rc<dyn Clock>,
    tasks: Tasks,
    after: After,
    pages: Pages,
    state: RefCell<State<W::Error>>,
}

pub struct Loader<W: Workspace> {
    inner: Rc<Inner<W>>,
}

impl<W: Workspace> Clone for Loader<W> {
    fn clone(&self) -> Self {
        Loader {
            inner: self.inner.clone(),
        }
    }
}

impl<W: Workspace> Loader<W> {
    /// Reads run as the tasks given, and stop with them.
    pub fn new(
        workspace: Rc<W>,
        store: Rc<RefCell<Store>>,
        clock: Rc<dyn Clock>,
        tasks: Tasks,
        after: After,
        pages: Pages,
    ) -> Loader<W> {
        let state = State {
            gathered: IndexMap::new(),
            gathering: false,
            reading: HashMap::new(),
        };
        Loader {
            inner: Rc::new(Inner {
                workspace,
                store,
                clock,
                tasks,
                after,
                pages,
                state: RefCell::new(state),
            }),
        }
    }

    pub fn busy(&self) -> Busy {
        let state = self.inner.state.borrow();
        Busy {
            gathering: state.gathering,
            reading: !state.reading.is_empty(),
        }
    }

    /// Reads what is needed, with whatever else is asked within the moment: asked now, and done once it is in the
    /// store, or failed with why the workspace couldn't answer, which the store only marks.
    pub fn load(
        &self,
        needs: Vec<Need>,
    ) -> impl Future<Output = Result<(), ReadFailed<W::Error>>> + use<W> {
        let mut waits: Vec<Read<W::Error>> = Vec::new();
        let mut wait = |read: Read<W::Error>| {
            if !waits.iter().any(|one| Rc::ptr_eq(one, &read)) {
                waits.push(read);
            }
        };
        let mut start = false;
        {
            let mut state = self.inner.state.borrow_mut();
            for need in needs {
                let slot = slot_of(&need);
                if let Some(being) = state.reading.get(&slot) {
                    wait(being.clone());
                    continue;
                }
                let waiting = state.gathered.get(&slot);
                let read = waiting.map_or_else(Signal::new, |one| one.read.clone());
                // Its newest part covers what moved in it.
                if waiting.is_none() || need.want == Want::Newest {
                    state.gathered.insert(
                        slot,
                        Waiting {
                            need,
                            read: read.clone(),
                        },
                    );
                }
                if !state.gathering {
                    state.gathering = true;
                    start = true;
                }
                wait(read);
            }
        }
        if start {
            let inner = self.inner.clone();
            let sleep = self.inner.clock.sleep(GATHER);
            self.inner.tasks.spawn(async move {
                // Cut short before it was asked, as the store stops: whoever waits on it is told so.
                let mut dropped = Dropped {
                    inner: inner.clone(),
                    armed: true,
                };
                sleep.await;
                dropped.armed = false;
                inner.ask();
            });
        }
        async move {
            for read in waits {
                read.wait().await?;
            }
            Ok(())
        }
    }
}

impl<W: Workspace> Inner<W> {
    /// Whoever waits on what was asked hears how it ended, and each is asked anew next time: a read that is under way
    /// no more is no read to wait for.
    fn told(&self, call: &[Waiting<W::Error>], how: Result<(), ReadFailed<W::Error>>) {
        for one in call {
            let slot = slot_of(&one.need);
            {
                let mut state = self.state.borrow_mut();
                if state
                    .reading
                    .get(&slot)
                    .is_some_and(|read| Rc::ptr_eq(read, &one.read))
                {
                    state.reading.remove(&slot);
                }
            }
            one.read.tell(how.clone());
        }
    }

    /// The gathered needs asked, as many to a call as a call takes.
    fn ask(self: Rc<Self>) {
        let calls: Vec<Vec<Waiting<W::Error>>> = {
            let mut state = self.state.borrow_mut();
            let waiting: Vec<Waiting<W::Error>> =
                std::mem::take(&mut state.gathered).into_values().collect();
            state.gathering = false;
            let calls: Vec<Vec<Waiting<W::Error>>> = waiting
                .chunks(COLLECTIONS_AT_ONCE)
                .map(<[Waiting<W::Error>]>::to_vec)
                .collect();
            for call in &calls {
                for one in call {
                    state.reading.insert(slot_of(&one.need), one.read.clone());
                }
            }
            calls
        };
        for call in calls {
            let inner = self.clone();
            self.tasks.spawn(async move { inner.read_once(call).await });
        }
    }

    async fn read_once(self: Rc<Self>, call: Vec<Waiting<W::Error>>) {
        let needs: Vec<Need> = call.iter().map(|one| one.need.clone()).collect();
        let asks: Vec<CollectionAsk> = needs.iter().map(|need| ask_of(need, &self.pages)).collect();
        // Cut short, as the store stops: what it asked shows as failed, and whoever waits is told so, never left
        // waiting on a read that is gone.
        let mut cut = CutShort {
            inner: self.clone(),
            call: call.clone(),
            asks: asks.clone(),
            sent: None,
            armed: true,
        };
        let sent = self.store.borrow_mut().mark();
        cut.sent = Some(sent);
        let answer = self.workspace.get_collections(asks.clone()).await;
        cut.armed = false;
        let failed = answer.is_err();
        let how = match answer {
            Ok(answer) => {
                let now = self.clock.now();
                self.store.borrow_mut().read(&asks, answer, now, Some(sent));
                Ok(())
            }
            Err(why) => {
                self.store.borrow_mut().failed(&asks, sent);
                // Whoever waits hears why, as a failure, whatever broke.
                Err(ReadFailed::Workspace(why))
            }
        };
        self.told(&call, how);
        (self.after)(needs, sent, failed);
    }

    /// What was gathered, cut short before it was asked: whoever waits on it is told so.
    fn dropped(&self) {
        let waiting: Vec<Waiting<W::Error>> = {
            let mut state = self.state.borrow_mut();
            if !state.gathering {
                return;
            }
            state.gathering = false;
            std::mem::take(&mut state.gathered).into_values().collect()
        };
        self.told(&waiting, Err(ReadFailed::Stopped));
    }
}

struct Dropped<W: Workspace> {
    inner: Rc<Inner<W>>,
    armed: bool,
}

impl<W: Workspace> Drop for Dropped<W> {
    fn drop(&mut self) {
        if self.armed {
            self.inner.dropped();
        }
    }
}

struct CutShort<W: Workspace> {
    inner: Rc<Inner<W>>,
    call: Vec<Waiting<W::Error>>,
    asks: Vec<CollectionAsk>,
    sent: Option<i64>,
    armed: bool,
}

impl<W: Workspace> Drop for CutShort<W> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(sent) = self.sent {
            self.inner.store.borrow_mut().failed(&self.asks, sent);
        }
        self.inner.told(&self.call, Err(ReadFailed::Stopped));
    }
}
