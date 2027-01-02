//! What keeps the store current with its workspace (docs/plans/sync.md, 2.2): it opens on what was kept, watches the
//! feed from where the store stands, asking for the objects of every kind and the items of the threads screens hold,
//! reads what a collection held needs as it needs it, and holds each press until what it caused arrives.
//!
//! A screen holds a collection while it shows it (`hold`, `release`). What the store kept of it shows at once; what it
//! lacks, or missed, is read, gathered with what else is asked within the moment. A thread's items are followed while
//! held, the watch asking for them, and for a moment after the last screen lets them go, so a screen that comes back
//! finds them current; then the watch asks for them no more, and they are kept, out of date from their next change,
//! and catch up from there (`since`) when held again. Of the collections kept unheld, boards and threads alike, the ones
//! let go longest ago go first, past a number.
//!
//! What a screen does shows at once: `hold`, `release`, `older` and `press` do their part as they are called, and what
//! they return only waits on the workspace.

use std::cell::{Ref, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use futures_lite::StreamExt;
use indexmap::IndexMap;

use super::loader::{Busy, Loader, Pages, ReadFailed, ask_of};
use super::runtime::{Clock, Runtime};
use super::tasks::{Task, Tasks};
use super::workspace::Workspace;
use crate::kept::Kept;
use crate::store::{ListenerId, Need, Press, Snapshot, Store};
use crate::wire::{CollectionKey, Failure, OBJECT_KINDS, ObjectsWanted, text_order};

/// How long a thread's items are followed after the last screen lets them go, in milliseconds.
pub const LET_GO: u64 = 5_000;
/// How many collections are kept, unheld, before those let go longest ago go: threads' items and boards alike.
pub const KEPT_UNHELD: usize = 16;
/// How long the watch waits to start again when it ends or breaks, and a read that failed or changed nothing waits.
pub const AGAIN: u64 = 1_000;
/// How long the store waits before keeping what changed (`Kept`).
pub const KEEP_AFTER: u64 = 2_000;
/// The most threads a watch follows (`ObjectsWanted.threads`): past these, the rest catch up as they change.
const FOLLOWED_AT_ONCE: usize = 200;

/// Where the store is kept between runs, and how long its pages are.
#[derive(Clone, Default)]
pub struct Options {
    pub kept: Option<Rc<dyn Kept>>,
    pub pages: Pages,
}

#[derive(Default)]
struct State {
    /// The threads followed though no screen holds them, each until its wait is out.
    lingering: IndexMap<String, Task>,
    watch: Option<Task>,
    watching_for: Option<String>,
    timer: Option<Task>,
    /// The collections whose last read failed, or left them needing what it asked, and when: asked again at once, a
    /// workspace that can't answer, or answers in a way this client doesn't know, would be asked for ever. They wait a
    /// moment.
    stuck: HashMap<String, u64>,
    again: Option<Task>,
    /// Whether keeping what changed waits its moment.
    keeping: bool,
}

struct Inner<W: Workspace> {
    store: Rc<RefCell<Store>>,
    workspace: Rc<W>,
    clock: Rc<dyn Clock>,
    tasks: Tasks,
    kept: Option<Rc<dyn Kept>>,
    pages: Pages,
    loader: Loader<W>,
    state: RefCell<State>,
}

/// The store, kept current with its workspace. Dropped, its tasks stop; `close` also keeps what changed.
pub struct Driver<W: Workspace> {
    inner: Rc<Inner<W>>,
}

impl<W: Workspace> Driver<W> {
    /// Opens on what was kept, and starts watching.
    pub async fn open(workspace: W, runtime: Runtime, options: Options) -> Driver<W> {
        let mut store = Store::new();
        if let Some(kept) = &options.kept
            && let Ok(Some(state)) = kept.read().await
        {
            store.restore(state);
        }
        // A kind the workspace works out anew is let go before anything is shown of it; and again each time the
        // watch starts.
        if let Ok(Some(said)) = workspace.projections().await {
            store.projections(&said);
        }
        let store = Rc::new(RefCell::new(store));
        let workspace = Rc::new(workspace);
        let tasks = Tasks::new(runtime.spawn);
        let inner = Rc::new_cyclic(|me: &Weak<Inner<W>>| {
            let me = me.clone();
            let after = Box::new(move |asked: Vec<Need>, sent: i64, failed: bool| {
                if let Some(me) = me.upgrade() {
                    me.read(asked, sent, failed);
                }
            });
            let loader = Loader::new(
                workspace.clone(),
                store.clone(),
                runtime.clock.clone(),
                tasks.clone(),
                after,
                options.pages,
            );
            Inner {
                store,
                workspace,
                clock: runtime.clock,
                tasks,
                kept: options.kept,
                pages: options.pages,
                loader,
                state: RefCell::new(State::default()),
            }
        });
        inner.prune();
        inner.rewatch();
        Driver { inner }
    }

    /// The store, to read: a borrow, let go before anything is asked of the driver.
    pub fn store(&self) -> Ref<'_, Store> {
        self.inner.store.borrow()
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.inner.store.borrow().snapshot()
    }

    /// Hears each snapshot as the store moves.
    pub fn subscribe(&self, listener: impl FnMut(&Arc<Snapshot>) + Send + 'static) -> ListenerId {
        self.inner.store.borrow_mut().subscribe(listener)
    }

    pub fn unsubscribe(&self, id: ListenerId) {
        self.inner.store.borrow_mut().unsubscribe(id);
    }

    /// Hears each batch of the feed the store took in, though nothing it shows moved.
    pub fn on_heard(&self, listener: impl FnMut() + Send + 'static) -> ListenerId {
        self.inner.store.borrow_mut().on_heard(listener)
    }

    pub fn stop_hearing(&self, id: ListenerId) {
        self.inner.store.borrow_mut().stop_hearing(id);
    }

    /// Whether reads are gathered or under way: what a test waits out.
    pub fn busy(&self) -> Busy {
        self.inner.loader.busy()
    }

    /// A screen holds a collection: what the store kept of it shows now, and what it returns is done once what it
    /// lacked is read, or the read failed, which its screen reads from the store.
    pub fn hold(&self, key: CollectionKey) -> impl Future<Output = ()> + use<W> {
        let inner = &self.inner;
        inner.store.borrow_mut().hold(&key);
        if let CollectionKey::Items { thread_id } = &key {
            let waiting = inner.state.borrow_mut().lingering.shift_remove(thread_id);
            if let Some(waiting) = waiting {
                waiting.abort();
            }
            inner.rewatch();
        }
        let need = inner.store.borrow().needs(&key);
        let load = need.map(|need| inner.loader.load(vec![need]));
        async move {
            if let Some(load) = load {
                let _ = load.await;
            }
        }
    }

    /// A screen lets a collection go.
    pub fn release(&self, key: &CollectionKey) {
        let inner = &self.inner;
        inner.store.borrow_mut().release(key);
        if inner.store.borrow().holders(key) > 0 {
            return;
        }
        let lingers = match key {
            CollectionKey::Items { thread_id } => {
                !inner.state.borrow().lingering.contains_key(thread_id)
            }
            _ => false,
        };
        if lingers && let CollectionKey::Items { thread_id } = key {
            let me = Rc::downgrade(inner);
            let sleep = inner.clock.sleep(LET_GO);
            let thread_id = thread_id.clone();
            let waiting = inner.tasks.spawn({
                let thread_id = thread_id.clone();
                async move {
                    sleep.await;
                    let Some(me) = me.upgrade() else { return };
                    me.state.borrow_mut().lingering.shift_remove(&thread_id);
                    me.rewatch();
                    me.prune();
                }
            });
            inner
                .state
                .borrow_mut()
                .lingering
                .insert(thread_id, waiting);
        }
        inner.prune();
    }

    /// A screen reaches the end of what is held: its next older page, asked now, done once read, or failed with why
    /// the workspace couldn't read it, for the screen to say.
    pub fn older(
        &self,
        key: &CollectionKey,
    ) -> impl Future<Output = Result<(), ReadFailed<W::Error>>> + use<W> {
        let need = self.inner.store.borrow().older(key);
        let load = need.map(|need| self.inner.loader.load(vec![need]));
        async move {
            match load {
                Some(load) => load.await,
                None => Ok(()),
            }
        }
    }

    /// Shows a press now, before anything waits, and sends it where it is run: its answer is the send's own. It is
    /// let go as what it caused arrives; taken back where the workspace refuses it by a code; and where the send fails
    /// otherwise, or is dropped before it ends, held until it is named or its time is out (store/presses.rs).
    pub fn press<A, E: Failure, F: Future<Output = Result<A, E>>>(
        &self,
        press: Press,
        send: F,
    ) -> impl Future<Output = Result<A, E>> + use<W, A, E, F> {
        let inner = &self.inner;
        let command_id = press.command_id.clone();
        let now = inner.clock.now();
        inner.store.borrow_mut().press(press, now);
        let mut sending = Sending {
            inner: Rc::downgrade(inner),
            command_id,
            ended: false,
        };
        async move {
            let answer = send.await;
            sending.ended = true;
            if let Some(me) = sending.inner.upgrade() {
                let now = me.clock.now();
                {
                    let mut store = me.store.borrow_mut();
                    match &answer {
                        Ok(_) => store.answered(&sending.command_id, now),
                        Err(failure)
                            if failure
                                .refusal()
                                .is_some_and(|refusal| refusal.took_nothing()) =>
                        {
                            store.refused(&sending.command_id)
                        }
                        Err(_) => store.lost(&sending.command_id, now),
                    }
                }
                me.settle();
            }
            answer
        }
    }

    /// Stops every task, then keeps what changed.
    pub async fn close(self) {
        let inner = self.inner.clone();
        drop(self);
        let Some(kept) = &inner.kept else { return };
        let unkept = inner.store.borrow().unkept();
        if unkept {
            let changes = inner.store.borrow_mut().keep();
            let _ = kept.write(changes).await;
        }
    }
}

impl<W: Workspace> Drop for Driver<W> {
    fn drop(&mut self) {
        self.inner.tasks.close();
    }
}

/// A press on its way: dropped before its send ended, it is lost.
struct Sending<W: Workspace> {
    inner: Weak<Inner<W>>,
    command_id: String,
    ended: bool,
}

impl<W: Workspace> Drop for Sending<W> {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        let Some(me) = self.inner.upgrade() else {
            return;
        };
        let now = me.clock.now();
        me.store.borrow_mut().lost(&self.command_id, now);
        me.settle();
    }
}

impl<W: Workspace> Inner<W> {
    fn followed(&self) -> Vec<String> {
        let state = self.state.borrow();
        let mut threads: BTreeSet<String> = state.lingering.keys().cloned().collect();
        for key in self.store.borrow().holding() {
            if let CollectionKey::Items { thread_id } = key {
                threads.insert(thread_id);
            }
        }
        let mut threads: Vec<String> = threads.into_iter().collect();
        threads.sort_by(|a, b| text_order(a, b));
        threads.truncate(FOLLOWED_AT_ONCE);
        threads
    }

    /// Everything held that isn't current asks the workspace, and what the presses that waited out their time need
    /// read again; the next press to wait out its time is waited for; and what changed is kept.
    fn settle(self: &Rc<Self>) {
        if self.tasks.is_closed() {
            return;
        }
        let now = self.clock.now();
        let wanted: Vec<Need> = {
            let store = self.store.borrow();
            let mut wanted: Vec<Need> = store
                .holding()
                .iter()
                .filter_map(|key| store.needs(key))
                .collect();
            wanted.extend(store.checks());
            wanted
        };
        let mut needs = Vec::new();
        let mut waits = false;
        {
            let state = self.state.borrow();
            for need in wanted {
                if let Some(since) = state.stuck.get(&need.key.name())
                    && now.saturating_sub(*since) < AGAIN
                {
                    waits = true;
                    continue;
                }
                needs.push(need);
            }
        }
        // Asked now, as they stand: what a read under way already asks waits for it. A read that fails shows as failed
        // in the store, and is asked again.
        if !needs.is_empty() {
            drop(self.loader.load(needs));
        }
        if waits && self.state.borrow().again.is_none() {
            let me = Rc::downgrade(self);
            let sleep = self.clock.sleep(AGAIN);
            let again = self.tasks.spawn(async move {
                sleep.await;
                let Some(me) = me.upgrade() else { return };
                me.state.borrow_mut().again = None;
                me.settle();
            });
            self.state.borrow_mut().again = Some(again);
        }
        self.arm();
        self.keep();
        if self.state.borrow().watch.is_none() {
            self.rewatch();
        }
    }

    /// Hears a read once it is in the store: a collection it left needing what it asked, or whose read failed, waits
    /// a moment before it is asked again.
    fn read(self: &Rc<Self>, asked: Vec<Need>, sent: i64, failed: bool) {
        let now = self.clock.now();
        for need in &asked {
            let still = self.store.borrow().needs(&need.key);
            let same =
                still.is_some_and(|still| ask_of(&still, &self.pages) == ask_of(need, &self.pages));
            let name = need.key.name();
            if failed || (same && !self.store.borrow().overtaken(&need.key, sent)) {
                self.state.borrow_mut().stuck.insert(name, now);
                if !failed {
                    self.store.borrow_mut().stuck(&need.key);
                }
            } else {
                self.state.borrow_mut().stuck.remove(&name);
            }
        }
        self.settle();
    }

    /// What changed is kept a moment after, once for whatever changes meanwhile: all of it again where a write failed.
    fn keep(self: &Rc<Self>) {
        let Some(kept) = self.kept.clone() else {
            return;
        };
        if self.state.borrow().keeping || !self.store.borrow().unkept() {
            return;
        }
        self.state.borrow_mut().keeping = true;
        let me = Rc::downgrade(self);
        let sleep = self.clock.sleep(KEEP_AFTER);
        self.tasks.spawn(async move {
            sleep.await;
            let Some(me) = me.upgrade() else { return };
            me.state.borrow_mut().keeping = false;
            let changes = me.store.borrow_mut().keep();
            let written = kept.write(changes).await;
            if written.is_err() {
                me.store.borrow_mut().keep_again_whole();
            }
        });
    }

    /// Waits for the next press to wait out its time; then what it needs read again is asked.
    fn arm(self: &Rc<Self>) {
        let before = self.state.borrow_mut().timer.take();
        let next = self.store.borrow().next_wait();
        if let Some(next) = next {
            let now = self.clock.now();
            let me = Rc::downgrade(self);
            let sleep = self.clock.sleep(next.saturating_sub(now));
            let timer = self.tasks.spawn(async move {
                sleep.await;
                let Some(me) = me.upgrade() else { return };
                me.state.borrow_mut().timer = None;
                let now = me.clock.now();
                me.store.borrow_mut().tick(now);
                me.settle();
            });
            self.state.borrow_mut().timer = Some(timer);
        }
        if let Some(before) = before {
            before.abort();
        }
    }

    /// Watches for what screens follow now: the watch before is stopped first, so none of its changes come after.
    fn rewatch(self: &Rc<Self>) {
        let threads = self.followed();
        let text = threads.join(" ");
        {
            let state = self.state.borrow();
            if state.watch.is_some() && state.watching_for.as_deref() == Some(text.as_str()) {
                return;
            }
        }
        if self.store.borrow().positions().is_none() {
            return;
        }
        let before = self.state.borrow_mut().watch.take();
        if let Some(before) = before {
            before.abort();
        }
        self.state.borrow_mut().watching_for = Some(text);
        self.store.borrow_mut().watching(threads.iter().cloned());
        let me = Rc::downgrade(self);
        let watch = self.tasks.spawn(async move {
            loop {
                let Some(inner) = me.upgrade() else { return };
                let (once, clock) = (
                    inner.clone().watch_once(threads.clone()),
                    inner.clock.clone(),
                );
                drop(inner);
                once.await;
                clock.sleep(AGAIN).await;
            }
        });
        self.state.borrow_mut().watch = Some(watch);
    }

    /// The feed, from where the store stands, until it ends or breaks; refused whole, the store starts over. The
    /// numbers each kind is worked out by are read first, each time: a workspace upgraded since works a kind out anew,
    /// which is let go before anything is heard of it.
    async fn watch_once(self: Rc<Self>, threads: Vec<String>) {
        if let Ok(Some(said)) = self.workspace.projections().await {
            self.store.borrow_mut().projections(&said);
        }
        self.settle();
        let Some(positions) = self.store.borrow().positions() else {
            return;
        };
        let wanted = ObjectsWanted {
            kinds: OBJECT_KINDS.iter().map(|kind| (*kind).to_owned()).collect(),
            threads: Some(threads),
        };
        let mut feed = self.workspace.watch_from(positions, wanted);
        while let Some(heard) = feed.next().await {
            match heard {
                Ok(events) => {
                    let now = self.clock.now();
                    self.store.borrow_mut().heard(events, now);
                    self.settle();
                }
                Err(failure) => {
                    if failure
                        .refusal()
                        .is_some_and(|refusal| refusal.is("SnapshotRequired", &[]))
                    {
                        self.store.borrow_mut().start_over();
                        self.settle();
                    }
                    return;
                }
            }
        }
    }

    /// Past the number kept unheld, the collections let go longest ago go: boards and threads alike, but the projects.
    fn prune(&self) {
        let unheld: Vec<CollectionKey> = {
            let state = self.state.borrow();
            self.store
                .borrow()
                .kept()
                .into_iter()
                .filter(|key| match key {
                    CollectionKey::Projects => false,
                    CollectionKey::Items { thread_id } => !state.lingering.contains_key(thread_id),
                    _ => true,
                })
                .collect()
        };
        let going = unheld.len().saturating_sub(KEPT_UNHELD);
        let mut store = self.store.borrow_mut();
        for key in &unheld[..going] {
            store.forget(key);
        }
    }
}
