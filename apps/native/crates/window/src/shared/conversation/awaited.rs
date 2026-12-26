//! What a thread's items wait for: its head, read again for the change that moved both (the renderer's `awaits`). The store
//! has the items as they come and the head is a read beside it, so shown as they came, new work would stand a moment under
//! an idle head: "Worked", then "Working", then "Worked". And what the head waits for ([`caught_up`]): the store, as far on
//! as it was read, or a turn would run while what it took still waits in the queue.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::Workspace;
use althar_store::store::ListenerId;
use althar_store::wire::CollectionKey;
use futures_lite::future::FutureExt;

use crate::model::Scope;

/// How long a head waits for the store at most, in milliseconds: past it, each shows as it is.
const CATCH_UP: u64 = 2_000;

/// Whether the store has a thread's items as current as the changes it heard, and has heard as far as `cursor`, or can't
/// read them; one with none to show yet waits for nothing.
fn stands_at(workspace: &Workspace, items: &str, cursor: i64) -> bool {
    let synced = workspace.synced();
    let snapshot = synced.snapshot();
    let Some(held) = snapshot.collections.get(items) else {
        return true;
    };
    held.members.is_empty()
        || held.failed
        || held.missing
        || (held.read && !held.stale && synced.store().cursor() >= cursor)
}

/// Hears the store go on, until it is dropped.
struct Hears {
    workspace: Rc<Workspace>,
    shown: ListenerId,
    heard: ListenerId,
}

impl Drop for Hears {
    fn drop(&mut self) {
        self.workspace.synced().unsubscribe(self.shown);
        self.workspace.synced().stop_hearing(self.heard);
    }
}

/// Done once the store has the thread's items as of `cursor`, where its head was read in the workspace's order, so the two
/// show as of one moment (the renderer's `caughtUp`); after a while all the same.
pub(super) async fn caught_up(
    workspace: Rc<Workspace>,
    clock: Scope,
    thread_id: String,
    cursor: i64,
) {
    let items = CollectionKey::Items { thread_id }.name();
    if stands_at(&workspace, &items, cursor) {
        return;
    }
    let (moved, moves) = async_channel::unbounded::<()>();
    let hears = Hears {
        shown: workspace.synced().subscribe(Box::new({
            let moved = moved.clone();
            move |_| {
                let _ = moved.try_send(());
            }
        })),
        heard: workspace.synced().on_heard(Box::new(move || {
            let _ = moved.try_send(());
        })),
        workspace,
    };
    async {
        while !stands_at(&hears.workspace, &items, cursor) {
            if moves.recv().await.is_err() {
                return;
            }
        }
    }
    .or(clock.sleep(CATCH_UP))
    .await;
}

/// The reads of a thread's head under way, or gathered for, which its items wait for. Clones are the same.
#[derive(Clone)]
pub struct Awaited {
    inner: Rc<Inner>,
}

struct Inner {
    scope: Scope,
    reads: Cell<usize>,
    /// Items came that wait.
    kept_back: Cell<bool>,
    /// A read landed with some kept back: they show with it, though another is under way.
    due: Cell<bool>,
}

/// One read of the head, awaited until it is dropped: landed, failed or given up.
pub struct Awaiting(Awaited);

impl Awaited {
    pub fn new(scope: &Scope) -> Awaited {
        Awaited {
            inner: Rc::new(Inner {
                scope: scope.clone(),
                reads: Cell::new(0),
                kept_back: Cell::new(false),
                due: Cell::new(false),
            }),
        }
    }

    /// A read of the head from now: from the change that asks for it, before it is sent.
    pub fn begin(&self) -> Awaiting {
        self.inner.reads.set(self.inner.reads.get() + 1);
        Awaiting(self.clone())
    }

    /// Whether items that came now wait; those kept back are told of as a read lands.
    pub(super) fn keeps_back(&self) -> bool {
        let waits = self.inner.reads.get() > 0 && !self.inner.due.take();
        self.inner.kept_back.set(waits);
        waits
    }

    /// A head shows that the store has the items of: they show with it, though another read is under way.
    pub(super) fn stands(&self) {
        self.inner.due.set(true);
        if self.inner.kept_back.take() {
            self.inner.scope.changed();
        }
    }

    /// What the items waited for no longer matters: they show.
    pub(super) fn shown(&self) {
        self.inner.kept_back.set(false);
        self.inner.due.set(false);
    }
}

impl Drop for Awaiting {
    fn drop(&mut self) {
        let inner = &self.0.inner;
        inner.reads.set(inner.reads.get().saturating_sub(1));
        if inner.kept_back.take() {
            inner.due.set(true);
            inner.scope.changed();
        }
    }
}
