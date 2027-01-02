//! The reads a workspace's screens make beside its store, each kept by its key for as long as it is wanted (the
//! renderer's TanStack Query cache, `data/reads.ts`): what a screen shows of one shows at once from what is kept, and is
//! read again only when the feed says it is out of date (`data/feed.ts`, ported in `reads::feed`), never by its age
//! unless its read says so. What the sync plan makes objects later moves to the store behind the same screens.
//!
//! A read is a [`Read`]: its key and how it is read. A screen watches one while it shows ([`Reads::watch`]); a hidden
//! screen's watch is not shown, and what it watches is read behind everything else the workspace has. A press changes
//! what is kept at once ([`Reads::set`]), and takes it back by reading again what the runtime kept.
//!
//! Its rules are TanStack's, as the renderer sets them: no read is ever cancelled; a read asked for while one is under
//! way joins it; a failed read keeps what was read before; a read nobody watches is let go after `kept_for`.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

use althar_contract::{Call, Lane};
use althar_store::sync::Runtime;
use async_channel::Sender;
use futures_lite::future::{BoxedLocal, FutureExt};

use crate::api::Calls;
use crate::errors::Failed;

/// How long a read nobody watches is kept (TanStack's `gcTime`), in milliseconds: five minutes.
pub const KEPT_FOR: u64 = 5 * 60 * 1000;

/// A read's key: its name, and what it is of, each a string or none (the renderer's `keys`, as arrays).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReadKey {
    pub name: &'static str,
    pub of: Vec<Option<String>>,
}

impl ReadKey {
    pub fn new(name: &'static str) -> ReadKey {
        ReadKey {
            name,
            of: Vec::new(),
        }
    }

    /// Of one more thing: a string, or none.
    pub fn of(mut self, part: impl Into<Option<String>>) -> ReadKey {
        self.of.push(part.into());
        self
    }

    /// Of one more string.
    pub fn and(self, part: &str) -> ReadKey {
        self.of(Some(part.to_owned()))
    }

    /// Whether it is named `name` and, where `first` is given, of that first.
    pub fn is(&self, name: &str, first: Option<Option<&str>>) -> bool {
        self.name == name
            && first.is_none_or(|first| self.of.first().map(|part| part.as_deref()) == Some(first))
    }
}

impl fmt::Debug for ReadKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)?;
        for part in &self.of {
            match part {
                Some(part) => write!(f, "/{part}")?,
                None => write!(f, "/-")?,
            }
        }
        Ok(())
    }
}

type Fetch = Rc<dyn Fn(&Calls, Lane) -> BoxedLocal<Result<Rc<dyn Any>, Failed>>>;

/// What hears the cache's events.
type Hears = Rc<dyn Fn(&ReadEvent)>;

/// A read: its key, how it is read, and how long what it read is good for.
pub struct Read<T> {
    pub key: ReadKey,
    fetch: Fetch,
    /// How long what was read is good for, in milliseconds, before a screen that comes to it reads it again (TanStack's
    /// `staleTime`): none, for ever, as the renderer's reads are, the feed saying when one is out of date.
    pub stale_after: Option<u64>,
    /// How long it is kept once nobody watches it; none, for the window's life.
    pub kept_for: Option<u64>,
    /// Whether two answers say the same: a screen is told only of one that says something else.
    same: Option<Same>,
    /// Whether it is given up under way once nobody wants it ([`Read::given_up`]).
    given_up: bool,
    _of: PhantomData<fn() -> T>,
}

impl<T> Clone for Read<T> {
    fn clone(&self) -> Self {
        Read {
            key: self.key.clone(),
            fetch: self.fetch.clone(),
            stale_after: self.stale_after,
            kept_for: self.kept_for,
            same: self.same.clone(),
            given_up: self.given_up,
            _of: PhantomData,
        }
    }
}

impl<T: 'static> Read<T> {
    /// A read made by `fetch`, given the workspace's calls and the lane it goes in.
    pub fn new(
        key: ReadKey,
        fetch: impl Fn(&Calls, Lane) -> BoxedLocal<Result<T, Failed>> + 'static,
    ) -> Read<T> {
        let fetch: Fetch = Rc::new(move |calls, lane| {
            let read = fetch(calls, lane);
            async move { read.await.map(|value| Rc::new(value) as Rc<dyn Any>) }.boxed_local()
        });
        Read {
            key,
            fetch,
            stale_after: None,
            kept_for: Some(KEPT_FOR),
            same: None,
            given_up: false,
            _of: PhantomData,
        }
    }

    /// A call's answer as it is, the call made with `payload` each time. One that says what the last did tells no one, as
    /// TanStack's shared structure draws nothing again.
    pub fn call<C>(key: ReadKey, payload: C::Payload) -> Read<T>
    where
        C: Call<Success = T>,
        C::Payload: Clone,
        T: PartialEq,
    {
        let read = Read::new(key, move |calls, lane| {
            calls.call_in::<C>(payload.clone(), lane)
        });
        read.compared()
    }

    /// Its answers compared, as a call's are ([`Read::call`]).
    pub fn compared(self) -> Read<T>
    where
        T: PartialEq,
    {
        self.compared_by(T::eq)
    }

    /// Its answers compared by `same`: for one that also says where in the feed it was read, which moves with every change
    /// anywhere, and which nothing that watches it draws.
    pub fn compared_by(mut self, same: fn(&T, &T) -> bool) -> Read<T> {
        self.same = Some(Rc::new(move |one, other| {
            match (one.downcast_ref::<T>(), other.downcast_ref::<T>()) {
                (Some(one), Some(other)) => same(one, other),
                _ => false,
            }
        }));
        self
    }

    pub fn stale_after(mut self, ms: Option<u64>) -> Read<T> {
        self.stale_after = ms;
        self
    }

    pub fn kept_for(mut self, ms: Option<u64>) -> Read<T> {
        self.kept_for = ms;
        self
    }

    /// Given up while it is under way once nobody watches it or waits on it, its call taken back from the workspace, as a
    /// `queryFn` that takes TanStack's `signal` is: a search for each letter typed would hold back the last one's.
    pub fn given_up(mut self) -> Read<T> {
        self.given_up = true;
        self
    }
}

type Same = Rc<dyn Fn(&dyn Any, &dyn Any) -> bool>;

/// What the cache says of a read as it moves, for the feed to follow what is under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadEvent {
    /// A read of it began.
    Began(ReadKey),
    /// A read of it landed, as read (not set by a press).
    Landed(ReadKey),
    /// It was let go.
    Removed(ReadKey),
}

/// Which reads an invalidation reads again at once: those a shown screen watches, every one the cache holds, or none
/// (only marked, read as a screen next comes to it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    Shown,
    All,
    None,
}

/// How a read stands, as a screen draws it.
#[derive(Clone, Debug, Default)]
pub struct Standing {
    /// What was last read, or set; none before the first read lands.
    pub data: Option<Rc<dyn Any>>,
    /// Why the last read failed, where it did (what was read before stays).
    pub failed: Option<Failed>,
    /// A read is under way.
    pub reading: bool,
    /// The feed said it is out of date, and it hasn't been read since.
    pub stale: bool,
}

struct Watcher {
    id: u64,
    shown: bool,
    told: Rc<dyn Fn()>,
    /// It has asked whether a read is under way ([`Watch::reading`]), and is told as one begins and ends; another isn't.
    follows: bool,
}

struct Entry {
    fetch: Option<Fetch>,
    data: Option<Rc<dyn Any>>,
    /// When what it holds was read, on the runtime's clock.
    read_at: u64,
    failed: Option<Failed>,
    reading: bool,
    /// Whether the read under way goes behind everything else: one wanted at once doesn't wait for it ([`Reads::hurry`]).
    behind: bool,
    /// Which read is under way: one let go of for a newer answer lands nowhere ([`Reads::read_over`]).
    turn: u64,
    stale: bool,
    /// How many presses that change it are on their way: it is read once they are answered ([`Reads::hold`]).
    held: usize,
    stale_after: Option<u64>,
    kept_for: Option<u64>,
    same: Option<Same>,
    given_up: bool,
    /// Held for as long as the read under way is wanted: let go of, a read that is given up ends where it is.
    wanted: Option<Sender<()>>,
    watchers: Vec<Watcher>,
    /// Who waits on the read under way, or the first.
    waiting: Vec<Rc<Slot>>,
    /// How many times it was let go of, so a wait to let it go knows whether it was watched again meanwhile.
    unwatched: u64,
}

impl Entry {
    fn read<T>(read: &Read<T>) -> Entry {
        Entry {
            same: read.same.clone(),
            given_up: read.given_up,
            ..Entry::new(Some(read.fetch.clone()), read.stale_after, read.kept_for)
        }
    }

    fn new(fetch: Option<Fetch>, stale_after: Option<u64>, kept_for: Option<u64>) -> Entry {
        Entry {
            fetch,
            same: None,
            given_up: false,
            wanted: None,
            data: None,
            read_at: 0,
            failed: None,
            reading: false,
            behind: false,
            turn: 0,
            stale: false,
            held: 0,
            stale_after,
            kept_for,
            watchers: Vec::new(),
            waiting: Vec::new(),
            unwatched: 0,
        }
    }

    fn shown(&self) -> bool {
        self.watchers.iter().any(|watcher| watcher.shown)
    }

    fn told(&self) -> Vec<Rc<dyn Fn()>> {
        self.watchers
            .iter()
            .map(|watcher| watcher.told.clone())
            .collect()
    }

    /// Those that show whether it is being read: the ones that said so, and, where it failed, all of them, whose Try again
    /// is busy while it is read again.
    fn following(&self) -> Vec<Rc<dyn Fn()>> {
        self.watchers
            .iter()
            .filter(|watcher| watcher.follows || self.failed.is_some())
            .map(|watcher| watcher.told.clone())
            .collect()
    }
}

struct Inner {
    calls: Calls,
    runtime: Runtime,
    entries: RefCell<HashMap<ReadKey, Entry>>,
    events: RefCell<Vec<(u64, Hears)>>,
    next: RefCell<u64>,
}

/// A read held back by a press on its way ([`Reads::hold`]), until this goes.
pub struct Hold {
    reads: Reads,
    key: ReadKey,
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.reads.let_through(&self.key);
    }
}

/// A workspace's reads beside its store. Clones are the same.
#[derive(Clone)]
pub struct Reads {
    inner: Rc<Inner>,
}

impl Reads {
    pub fn new(calls: Calls, runtime: Runtime) -> Reads {
        Reads {
            inner: Rc::new(Inner {
                calls,
                runtime,
                entries: RefCell::new(HashMap::new()),
                events: RefCell::new(Vec::new()),
                next: RefCell::new(0),
            }),
        }
    }

    pub fn calls(&self) -> &Calls {
        &self.inner.calls
    }

    /// What is kept of a read, where it is (`getQueryData`).
    pub fn get<T: 'static>(&self, key: &ReadKey) -> Option<Rc<T>> {
        let entries = self.inner.entries.borrow();
        let data = entries.get(key)?.data.clone()?;
        data.downcast::<T>().ok()
    }

    /// How a read stands.
    pub fn standing(&self, key: &ReadKey) -> Option<Standing> {
        let entries = self.inner.entries.borrow();
        let entry = entries.get(key)?;
        Some(Standing {
            data: entry.data.clone(),
            failed: entry.failed.clone(),
            reading: entry.reading,
            stale: entry.stale,
        })
    }

    /// Whether the cache holds a read by this key.
    pub fn has(&self, key: &ReadKey) -> bool {
        self.inner.entries.borrow().contains_key(key)
    }

    /// The keys of every read held named `name`, and, where `first` is given, of that first (`findAll`).
    pub fn keys(&self, name: &str, first: Option<Option<&str>>) -> Vec<ReadKey> {
        let mut keys: Vec<ReadKey> = self
            .inner
            .entries
            .borrow()
            .keys()
            .filter(|key| key.is(name, first))
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    /// Every key held.
    pub fn all(&self) -> Vec<ReadKey> {
        let mut keys: Vec<ReadKey> = self.inner.entries.borrow().keys().cloned().collect();
        keys.sort();
        keys
    }

    /// Watches a read while a screen shows it, or keeps it hidden (`shown` false): read now where nothing is kept of
    /// it, or what is kept is out of date, and `told` each time it moves after. Drop the watch to let it go.
    pub fn watch<T: 'static>(
        &self,
        read: &Read<T>,
        shown: bool,
        told: impl Fn() + 'static,
    ) -> Watch<T> {
        let id = self.next();
        let now = self.inner.runtime.clock.now();
        let wanted = {
            let mut entries = self.inner.entries.borrow_mut();
            let entry = entries
                .entry(read.key.clone())
                .or_insert_with(|| Entry::read(read));
            if entry.fetch.is_none() {
                entry.fetch = Some(read.fetch.clone());
                entry.same = read.same.clone();
                entry.given_up = read.given_up;
            }
            entry.watchers.push(Watcher {
                id,
                shown,
                told: Rc::new(told),
                follows: false,
            });
            let old = entry
                .stale_after
                .is_some_and(|after| now.saturating_sub(entry.read_at) >= after);
            !entry.reading && (entry.data.is_none() || entry.stale || old)
        };
        if wanted {
            self.read_now(
                &read.key,
                if shown {
                    Lane::Immediate
                } else {
                    Lane::Background
                },
            );
        } else if shown {
            self.hurry(&read.key);
        }
        Watch {
            reads: Rc::downgrade(&self.inner),
            key: read.key.clone(),
            id,
            _of: PhantomData,
        }
    }

    /// What a read holds, read where nothing is kept of it (`ensureQueryData`): what is kept at once, else the read
    /// under way, or one begun now, in the lane a screen waits on.
    pub fn ensure<T: 'static>(&self, read: &Read<T>) -> BoxedLocal<Result<Rc<T>, Failed>> {
        if let Some(kept) = self.get::<T>(&read.key) {
            return async move { Ok(kept) }.boxed_local();
        }
        self.reading(read, Lane::Immediate, false)
    }

    /// Reads it now, and what it read (`fetchQuery`): one under way is joined.
    pub fn fetch<T: 'static>(
        &self,
        read: &Read<T>,
        lane: Lane,
    ) -> BoxedLocal<Result<Rc<T>, Failed>> {
        self.reading(read, lane, true)
    }

    /// Reads it as it is from now, and what it read: one under way, which may have begun before what is asked about, lands
    /// first, and it is read once more. Those asked meanwhile share that one, so changes that keep coming never hold it up.
    pub fn fetch_since<T: 'static>(
        &self,
        read: &Read<T>,
        lane: Lane,
    ) -> BoxedLocal<Result<Rc<T>, Failed>> {
        let under_way = (self.inner.entries.borrow())
            .get(&read.key)
            .is_some_and(|entry| entry.reading);
        let first = self.fetch(read, lane);
        if !under_way {
            return first;
        }
        let (reads, read) = (self.clone(), read.clone());
        async move {
            let _ = first.await;
            reads.fetch(&read, lane).await
        }
        .boxed_local()
    }

    /// Reads it ahead where nothing is kept of it, or it is out of date, nobody waiting on it (`prefetchQuery`): what
    /// a hover reads before the click that opens it.
    pub fn read_ahead<T: 'static>(&self, read: &Read<T>) {
        let wanted = {
            let mut entries = self.inner.entries.borrow_mut();
            let entry = entries
                .entry(read.key.clone())
                .or_insert_with(|| Entry::read(read));
            !entry.reading && (entry.data.is_none() || entry.stale)
        };
        if wanted {
            self.read_now(&read.key, Lane::Immediate);
        }
        self.let_go_later(&read.key);
    }

    /// Changes what is kept of a read at once, as a press shows it (`setQueryData`): `change` is given what is kept,
    /// and what it gives is kept, or the read is left as it was where it gives none. Not a read: what was read is no
    /// newer for it. What says the same as what is kept tells no one, as a read that lands does.
    pub fn set<T: 'static>(&self, key: &ReadKey, change: impl FnOnce(Option<&T>) -> Option<T>) {
        let told = {
            let mut entries = self.inner.entries.borrow_mut();
            let entry = entries
                .entry(key.clone())
                .or_insert_with(|| Entry::new(None, None, Some(KEPT_FOR)));
            let was = entry.data.clone();
            let was = was.as_ref().and_then(|data| data.downcast_ref::<T>());
            let Some(next) = change(was) else {
                return;
            };
            let next: Rc<dyn Any> = Rc::new(next);
            let same = match (&entry.same, &entry.data) {
                (Some(same), Some(had)) => same(had.as_ref(), next.as_ref()),
                _ => false,
            };
            if same {
                return;
            }
            entry.data = Some(next);
            entry.told()
        };
        for told in told {
            told();
        }
        self.let_go_later(key);
    }

    /// Holds a read back while a press that changes it is on its way, for as long as what it gives is kept: one under
    /// way, which may have begun before the press, is let go of, so it doesn't land over what the press shows, and none
    /// begins. Once no press holds it, it is read where it is out of date and a screen shows it or something waits on it.
    pub fn hold(&self, key: &ReadKey) -> Hold {
        if let Some(entry) = self.inner.entries.borrow_mut().get_mut(key) {
            entry.held += 1;
            if std::mem::replace(&mut entry.reading, false) {
                entry.turn += 1;
                entry.stale = true;
            }
        }
        Hold {
            reads: self.clone(),
            key: key.clone(),
        }
    }

    fn let_through(&self, key: &ReadKey) {
        let read = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            entry.held = entry.held.saturating_sub(1);
            entry.held == 0
                && !entry.reading
                && (entry.stale && entry.shown() || !entry.waiting.is_empty())
        };
        if read {
            self.read_now(key, Lane::Immediate);
        }
    }

    /// Keeps an answer the workspace gave to a read made apart, as if the read had landed now: one under way, which may
    /// have begun before it, is let go of, and what it answers is dropped (`cancelQueries`, then `fetchQuery`).
    pub fn answered<T: 'static>(&self, key: &ReadKey, answer: T) {
        let turn = {
            let mut entries = self.inner.entries.borrow_mut();
            let entry = entries
                .entry(key.clone())
                .or_insert_with(|| Entry::new(None, None, Some(KEPT_FOR)));
            entry.turn += 1;
            entry.turn
        };
        self.landed(key, turn, Ok(Rc::new(answer)));
    }

    /// Marks a read out of date, and reads it again at once where `again` says (`invalidateQueries`, never cancelling
    /// a read under way: one asked for while one is reading is that one). In `lane`.
    pub fn invalidate(&self, key: &ReadKey, again: Again, lane: Lane) {
        let read = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            entry.stale = true;
            let read = match again {
                Again::Shown => entry.shown(),
                Again::All => true,
                Again::None => false,
            };
            read && !entry.reading && entry.fetch.is_some()
        };
        if read {
            self.read_now(key, lane);
        }
    }

    /// Lets go of a read under way, which may have begun before a change was kept, so what it answers is dropped; the
    /// read is out of date, and read again at once where a screen shows it or something waits on it (`cancelQueries`,
    /// then `invalidateQueries`).
    pub fn read_over(&self, key: &ReadKey, lane: Lane) {
        let read = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            entry.reading = false;
            entry.turn += 1;
            entry.stale = true;
            entry.fetch.is_some() && (entry.shown() || !entry.waiting.is_empty())
        };
        if read {
            self.read_now(key, lane);
        }
    }

    /// Reads it again now where it is held, a read under way being that one (`refetchQueries`).
    pub fn refetch(&self, key: &ReadKey, lane: Lane) {
        let read = {
            let entries = self.inner.entries.borrow();
            entries
                .get(key)
                .is_some_and(|entry| !entry.reading && entry.fetch.is_some())
        };
        if read {
            self.read_now(key, lane);
        }
    }

    /// The reads on show whose last read failed (`refetchQueries`' active ones whose status is an error).
    fn failed_shown(&self) -> Vec<(ReadKey, bool)> {
        let entries = self.inner.entries.borrow();
        let mut failed: Vec<_> = (entries.iter())
            .filter(|(_, entry)| entry.failed.is_some() && entry.shown())
            .map(|(key, entry)| (key.clone(), entry.reading))
            .collect();
        failed.sort();
        failed
    }

    /// Reads again now whatever on show failed.
    pub fn refetch_failed(&self, lane: Lane) {
        for (key, _) in self.failed_shown() {
            self.refetch(&key, lane);
        }
    }

    /// Whether anything on show that failed is being read again.
    pub fn reading_failed(&self) -> bool {
        self.failed_shown().iter().any(|(_, reading)| *reading)
    }

    /// Lets go of a read (`removeQueries`).
    pub fn remove(&self, key: &ReadKey) {
        let removed = self.inner.entries.borrow_mut().remove(key).is_some();
        if removed {
            self.tell(&ReadEvent::Removed(key.clone()));
        }
    }

    /// Every read starts again, as the workspace refused the watch whole (`resetQueries`): each is out of date, and
    /// those a screen shows are read again at once; what was read stays shown until they land.
    pub fn reset(&self) {
        let keys = self.all();
        for key in keys {
            self.invalidate(&key, Again::Shown, Lane::Immediate);
        }
    }

    /// Hears what the cache says of its reads as they move, until the id given is let go (`unlisten`).
    pub fn listen(&self, listener: impl Fn(&ReadEvent) + 'static) -> u64 {
        let id = self.next();
        self.inner.events.borrow_mut().push((id, Rc::new(listener)));
        id
    }

    pub fn unlisten(&self, id: u64) {
        self.inner.events.borrow_mut().retain(|(one, _)| *one != id);
    }

    fn next(&self) -> u64 {
        let mut next = self.inner.next.borrow_mut();
        *next += 1;
        *next
    }

    fn tell(&self, event: &ReadEvent) {
        let listeners: Vec<Hears> = self
            .inner
            .events
            .borrow()
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener(event);
        }
    }

    fn reading<T: 'static>(
        &self,
        read: &Read<T>,
        lane: Lane,
        again: bool,
    ) -> BoxedLocal<Result<Rc<T>, Failed>> {
        let slot = Rc::new(Slot::default());
        let start = {
            let mut entries = self.inner.entries.borrow_mut();
            let entry = entries
                .entry(read.key.clone())
                .or_insert_with(|| Entry::read(read));
            if entry.fetch.is_none() {
                entry.fetch = Some(read.fetch.clone());
                entry.same = read.same.clone();
                entry.given_up = read.given_up;
            }
            entry.waiting.push(slot.clone());
            !entry.reading && (again || entry.data.is_none())
        };
        if start {
            self.read_now(&read.key, lane);
        } else if lane == Lane::Immediate {
            self.hurry(&read.key);
        }
        self.let_go_later(&read.key);
        async move {
            let data = Waiting(slot).await?;
            data.downcast::<T>().map_err(|_| {
                Failed::unsent(althar_contract::ApiError::request_failed(
                    "a read of another type",
                ))
            })
        }
        .boxed_local()
    }

    /// Begins a read of `key`, which nothing is reading.
    fn read_now(&self, key: &ReadKey, lane: Lane) {
        let (fetch, turn, following, given_up) = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            let Some(fetch) = entry.fetch.clone() else {
                return;
            };
            if entry.held > 0 {
                entry.stale = true;
                return;
            }
            entry.reading = true;
            entry.behind = lane == Lane::Background;
            let given_up = entry.given_up.then(|| {
                let (wanted, given_up) = async_channel::bounded(1);
                entry.wanted = Some(wanted);
                given_up
            });
            (fetch, entry.turn, entry.following(), given_up)
        };
        self.tell(&ReadEvent::Began(key.clone()));
        for told in following {
            told();
        }
        let me = Rc::downgrade(&self.inner);
        let key = key.clone();
        // One that goes behind is asked for once what begins it is done: a screen made hidden and shown at once has let go
        // of it by then, for one that doesn't.
        let read = (lane == Lane::Immediate).then(|| fetch(&self.inner.calls, lane));
        self.inner.runtime.spawn.spawn(
            async move {
                let read = match read {
                    Some(read) => read,
                    None => {
                        let Some(inner) = me.upgrade() else { return };
                        let current = (inner.entries.borrow().get(&key))
                            .is_some_and(|entry| entry.reading && entry.turn == turn);
                        if !current {
                            return;
                        }
                        fetch(&inner.calls, lane)
                    }
                };
                let answer = match given_up {
                    None => read.await,
                    // Nothing is ever sent: it ends as what wants the read is let go of, and the read is dropped with it.
                    Some(given_up) => {
                        let given_up = async move { given_up.recv().await.ok() };
                        match async { Some(read.await) }
                            .or(async { given_up.await.and(None) })
                            .await
                        {
                            Some(answer) => answer,
                            None => return,
                        }
                    }
                };
                let Some(inner) = me.upgrade() else { return };
                let reads = Reads { inner };
                reads.landed(&key, turn, answer);
            }
            .boxed_local(),
        );
    }

    /// It is wanted now, with nothing kept of it to show: a read of it that went behind everything else is let go of, for
    /// one that doesn't. The one behind may wait for the first screen, which may be what wants it.
    fn hurry(&self, key: &ReadKey) {
        let read = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            let behind = entry.reading && entry.behind && entry.data.is_none();
            if behind {
                entry.turn += 1;
            }
            behind
        };
        if read {
            self.read_now(key, Lane::Immediate);
        }
    }

    fn landed(&self, key: &ReadKey, turn: u64, answer: Result<Rc<dyn Any>, Failed>) {
        let now = self.inner.runtime.clock.now();
        let (waiting, told, ok) = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            if entry.turn != turn {
                return;
            }
            entry.reading = false;
            let ok = answer.is_ok();
            let again = match (&entry.same, &entry.data, &answer) {
                (Some(same), Some(had), Ok(now)) => {
                    entry.failed.is_none() && same(had.as_ref(), now.as_ref())
                }
                // Failed again as it had: nothing new to say either.
                (Some(_), _, Err(failed)) => entry.failed.as_ref() == Some(failed),
                _ => false,
            };
            match &answer {
                Ok(_) if again => {
                    entry.read_at = now;
                    entry.stale = false;
                }
                Ok(data) => {
                    entry.data = Some(data.clone());
                    entry.read_at = now;
                    entry.failed = None;
                    entry.stale = false;
                }
                Err(failed) => entry.failed = Some(failed.clone()),
            }
            let told = if again {
                entry.following()
            } else {
                entry.told()
            };
            (std::mem::take(&mut entry.waiting), told, ok)
        };
        for slot in waiting {
            slot.fill(answer.clone());
        }
        if ok {
            self.tell(&ReadEvent::Landed(key.clone()));
        }
        for told in told {
            told();
        }
        self.let_go_later(key);
    }

    fn unwatch(&self, key: &ReadKey, id: u64) {
        {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            entry.watchers.retain(|watcher| watcher.id != id);
            let wanted = !entry.watchers.is_empty() || !entry.waiting.is_empty();
            if entry.given_up && entry.reading && !wanted {
                entry.reading = false;
                entry.turn += 1;
                entry.wanted = None;
            }
        }
        self.let_go_later(key);
    }

    fn set_shown(&self, key: &ReadKey, id: u64, shown: bool) {
        let (comes, read) = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            let Some(watcher) = entry.watchers.iter_mut().find(|watcher| watcher.id == id) else {
                return;
            };
            let was = watcher.shown;
            watcher.shown = shown;
            // Shown again: what the feed marked meanwhile is read now, and what failed, as only what shows is read again when
            // the workspace is back.
            let comes = shown && !was;
            (
                comes,
                comes
                    && (entry.stale || entry.failed.is_some())
                    && !entry.reading
                    && entry.fetch.is_some(),
            )
        };
        if read {
            self.read_now(key, Lane::Immediate);
        } else if comes {
            self.hurry(key);
        }
    }

    /// Lets go of a read once nobody has watched it, or waited on it, for as long as it is kept.
    fn let_go_later(&self, key: &ReadKey) {
        let (count, kept_for) = {
            let mut entries = self.inner.entries.borrow_mut();
            let Some(entry) = entries.get_mut(key) else {
                return;
            };
            if !entry.watchers.is_empty() || entry.reading || !entry.waiting.is_empty() {
                return;
            }
            let Some(kept_for) = entry.kept_for else {
                return;
            };
            entry.unwatched += 1;
            (entry.unwatched, kept_for)
        };
        let me = Rc::downgrade(&self.inner);
        let sleep = self.inner.runtime.clock.sleep(kept_for);
        let key = key.clone();
        self.inner.runtime.spawn.spawn(
            async move {
                sleep.await;
                let Some(inner) = me.upgrade() else { return };
                let reads = Reads { inner };
                let gone = {
                    let mut entries = reads.inner.entries.borrow_mut();
                    let idle = entries.get(&key).is_some_and(|entry| {
                        entry.unwatched == count
                            && entry.watchers.is_empty()
                            && !entry.reading
                            && entry.waiting.is_empty()
                    });
                    idle && entries.remove(&key).is_some()
                };
                if gone {
                    reads.tell(&ReadEvent::Removed(key));
                }
            }
            .boxed_local(),
        );
    }
}

/// A screen's watch of a read: what it holds, as it moves. Dropped, it lets the read go.
pub struct Watch<T> {
    reads: Weak<Inner>,
    key: ReadKey,
    id: u64,
    _of: PhantomData<fn() -> T>,
}

impl<T: 'static> Watch<T> {
    pub fn key(&self) -> &ReadKey {
        &self.key
    }

    fn reads(&self) -> Option<Reads> {
        self.reads.upgrade().map(|inner| Reads { inner })
    }

    /// What was last read, or set.
    pub fn data(&self) -> Option<Rc<T>> {
        self.reads()?.get::<T>(&self.key)
    }

    /// Why the last read failed, where it did.
    pub fn failed(&self) -> Option<Failed> {
        self.reads()?.standing(&self.key)?.failed
    }

    /// Whether a read is under way; it is told from then on as one begins and ends.
    pub fn reading(&self) -> bool {
        let Some(reads) = self.reads() else {
            return false;
        };
        let mut entries = reads.inner.entries.borrow_mut();
        let Some(entry) = entries.get_mut(&self.key) else {
            return false;
        };
        for watcher in &mut entry.watchers {
            watcher.follows |= watcher.id == self.id;
        }
        entry.reading
    }

    /// The screen shows, or is kept hidden: shown again, what the feed marked meanwhile is read at once.
    pub fn set_shown(&self, shown: bool) {
        if let Some(reads) = self.reads() {
            reads.set_shown(&self.key, self.id, shown);
        }
    }
}

impl<T> Drop for Watch<T> {
    fn drop(&mut self) {
        if let Some(inner) = self.reads.upgrade() {
            Reads { inner }.unwatch(&self.key, self.id);
        }
    }
}

/// Where a read's answer is put for whoever waits on it.
#[derive(Default)]
struct Slot {
    answer: RefCell<Option<Result<Rc<dyn Any>, Failed>>>,
    waker: RefCell<Option<Waker>>,
}

impl Slot {
    fn fill(&self, answer: Result<Rc<dyn Any>, Failed>) {
        *self.answer.borrow_mut() = Some(answer);
        if let Some(waker) = self.waker.borrow_mut().take() {
            waker.wake();
        }
    }
}

/// A wait on a read's answer.
struct Waiting(Rc<Slot>);

impl Future for Waiting {
    type Output = Result<Rc<dyn Any>, Failed>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(answer) = self.0.answer.borrow_mut().take() {
            return Poll::Ready(answer);
        }
        *self.0.waker.borrow_mut() = Some(context.waker().clone());
        Poll::Pending
    }
}
