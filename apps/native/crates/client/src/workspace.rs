//! One workspace's store, kept current with it by the store's driver (`Synced`), and where its commands go (`Sender`),
//! which a screen reaches only through a press (`Workspace::press`). One for each workspace the app is connected to
//! (`Workspaces`).

use std::cell::{Ref, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use althar_contract::{ApiError, Call, CallKind};
use althar_store::store::{ListenerId, Snapshot, Store};
use althar_store::sync::{Busy, Driver, ReadFailed, Workspace as StoreWorkspace};
use althar_store::wire::{CollectionKey, Failure, Refusal};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::Value;

use crate::api::Calls;
use crate::connected::Connected;
use crate::errors::Failed;
use crate::live::LiveLane;
use crate::press::Press;
use crate::reads::{Feed, Reads};
use althar_store::sync::{Runtime, Tasks};

/// What hears the store move: from inside its update, on the thread the store runs on.
pub type Listener = Box<dyn FnMut(&Arc<Snapshot>) + Send>;

/// The store's driver, as whoever reads the store asks it, whatever workspace it keeps current with.
pub trait Synced {
    /// The store, to read: a borrow, let go before anything is asked of it.
    fn store(&self) -> Ref<'_, Store>;
    fn snapshot(&self) -> Arc<Snapshot>;
    /// A screen holds a collection while it shows it: what the store kept of it shows now; done once what it lacked is
    /// read, or the read failed.
    fn hold(&self, key: CollectionKey) -> BoxedLocal<()>;
    fn release(&self, key: &CollectionKey);
    /// The next older page of a collection: done once read, or failed with the workspace's refusal where it gave one.
    fn older(&self, key: &CollectionKey) -> BoxedLocal<Result<(), Option<Refusal>>>;
    /// Shows a press now, and holds it until what it caused arrives; `send` sends its command.
    fn press(
        &self,
        press: althar_store::store::Press,
        send: BoxedLocal<Result<(), Failed>>,
    ) -> BoxedLocal<Result<(), Failed>>;
    /// Hears each snapshot as the store moves.
    fn subscribe(&self, listener: Listener) -> ListenerId;
    fn unsubscribe(&self, id: ListenerId);
    /// Hears each batch of the feed the store took in, though nothing shown moved: what waits for it to stand as far on as
    /// a read beside it.
    fn on_heard(&self, listener: Box<dyn FnMut() + Send>) -> ListenerId;
    fn stop_hearing(&self, id: ListenerId);
    /// Whether reads are gathered or under way: what the window waits out before it is still.
    fn busy(&self) -> Busy;
}

impl<W: StoreWorkspace> Synced for Driver<W> {
    fn store(&self) -> Ref<'_, Store> {
        Driver::store(self)
    }

    fn snapshot(&self) -> Arc<Snapshot> {
        Driver::snapshot(self)
    }

    fn hold(&self, key: CollectionKey) -> BoxedLocal<()> {
        Driver::hold(self, key).boxed_local()
    }

    fn release(&self, key: &CollectionKey) {
        Driver::release(self, key);
    }

    fn older(&self, key: &CollectionKey) -> BoxedLocal<Result<(), Option<Refusal>>> {
        let older = Driver::older(self, key);
        async move {
            older.await.map_err(|failed| match failed {
                ReadFailed::Workspace(error) => error.refusal(),
                ReadFailed::Stopped => None,
            })
        }
        .boxed_local()
    }

    fn press(
        &self,
        press: althar_store::store::Press,
        send: BoxedLocal<Result<(), Failed>>,
    ) -> BoxedLocal<Result<(), Failed>> {
        Driver::press(self, press, send).boxed_local()
    }

    fn subscribe(&self, mut listener: Listener) -> ListenerId {
        Driver::subscribe(self, move |snapshot| listener(snapshot))
    }

    fn unsubscribe(&self, id: ListenerId) {
        Driver::unsubscribe(self, id);
    }

    fn on_heard(&self, listener: Box<dyn FnMut() + Send>) -> ListenerId {
        Driver::on_heard(self, listener)
    }

    fn stop_hearing(&self, id: ListenerId) {
        Driver::stop_hearing(self, id);
    }

    fn busy(&self) -> Busy {
        Driver::busy(self)
    }
}

/// Where a workspace's commands go: its connection's client, which sends each by its name with what it takes, and,
/// on this computer's runtime, tries it again where the answer didn't come back (`Commands`). Only a press reaches it.
/// What it gives sends the command as it is first waited on, never before: a press shows first.
pub trait Sender {
    fn command(&self, tag: &'static str, payload: Value) -> BoxedLocal<Result<(), Failed>>;
}

/// A workspace the app is connected to: its store, its other reads, its calls, and what its work runs on.
pub struct Workspace {
    /// Which it is, as `Workspaces` keeps it.
    pub id: String,
    /// What it is saved as on this computer, where it is another's.
    named: RefCell<Option<String>>,
    synced: Box<dyn Synced>,
    sender: Box<dyn Sender>,
    calls: Calls,
    reads: Reads,
    feed: Feed,
    live: LiveLane,
    /// What it watches for as long as it is kept.
    tasks: Tasks,
    runtime: Runtime,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.tasks.close();
    }
}

impl Workspace {
    pub fn new(
        id: impl Into<String>,
        synced: impl Synced + 'static,
        sender: impl Sender + 'static,
        calls: Calls,
        runtime: Runtime,
    ) -> Workspace {
        let reads = Reads::new(calls.clone(), runtime.clone());
        Workspace {
            id: id.into(),
            named: RefCell::default(),
            synced: Box::new(synced),
            sender: Box::new(sender),
            feed: Feed::new(&reads, &runtime),
            reads,
            calls,
            live: LiveLane::new(),
            tasks: Tasks::new(runtime.spawn.clone()),
            runtime,
        }
    }

    /// What it is saved as on this computer; none for this computer's own, and until it is told.
    pub fn named(&self) -> Option<String> {
        self.named.borrow().clone()
    }

    /// It is saved as this.
    pub fn name(&self, name: Option<String>) {
        *self.named.borrow_mut() = name;
    }

    /// The store, as a screen reads it and holds what it shows.
    pub fn synced(&self) -> &dyn Synced {
        self.synced.as_ref()
    }

    /// What a screen reads beside the store, each by its key (`Reads`, the renderer's cache).
    pub fn reads(&self) -> &Reads {
        &self.reads
    }

    /// What keeps those reads current as the workspace changes (`reads::feed`).
    pub fn feed(&self) -> &Feed {
        &self.feed
    }

    /// What happens now, apart from its logs, for who listens (`live`).
    pub fn live(&self) -> &LiveLane {
        &self.live
    }

    /// Watches what happens now through its connection, for as long as it is kept.
    pub fn follow_live(&self, connected: Connected) {
        crate::live::follow(
            connected,
            self.feed.clone(),
            self.live.clone(),
            &self.runtime,
            &self.tasks,
        );
    }

    /// Its calls: a read a screen makes itself, or a press's command (`Presses`).
    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    /// What its work runs on: the app's executor and clock, or a test's.
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// The one way a screen changes the workspace: a press shows what it does at once, its command goes after, and it
    /// is let go once what it caused arrives, or taken back where the workspace took nothing, with why for the screen
    /// to say. The send is begun only once what it shows is in the store, so nothing waits on it to show.
    pub fn press<C: Call>(&self, press: Press<C>) -> BoxedLocal<Result<(), Failed>> {
        self.press_after(None, press)
    }

    /// The same, its command sent once `first` went, as an agent is started before what is said to it. Where `first`
    /// fails nothing was sent, and what the press shows is taken back as a refused one's is.
    pub fn press_after<C: Call>(
        &self,
        first: Option<BoxedLocal<Result<(), Failed>>>,
        press: Press<C>,
    ) -> BoxedLocal<Result<(), Failed>> {
        debug_assert_eq!(
            C::RULES.kind,
            CallKind::Command,
            "only a command is pressed"
        );
        let (stored, command) = press.into_parts();
        let send = match serde_json::to_value(command) {
            Ok(payload) => self.sender.command(C::RULES.tag, payload),
            Err(error) => {
                let failed = Failed::of(ApiError::request_failed(error.to_string()));
                async move { Err(failed) }.boxed_local()
            }
        };
        let Some(first) = first else {
            return self.synced.press(stored, send);
        };
        let after = async move {
            if let Err(failed) = first.await {
                // The store holds a press that had no answer until its time is out: this one never left.
                return Err(if failed.answered() {
                    failed
                } else {
                    Failed::not_sent()
                });
            }
            send.await
        };
        self.synced.press(stored, after.boxed_local())
    }

    /// The same, with what the workspace answered, for a press whose answer the screen needs.
    pub fn press_for<C>(&self, press: Press<C>) -> BoxedLocal<Result<C::Success, Failed>>
    where
        C: Call + 'static,
        C::Success: 'static,
    {
        debug_assert_eq!(
            C::RULES.kind,
            CallKind::Command,
            "only a command is pressed"
        );
        let (stored, command) = press.into_parts();
        let answered = Rc::new(RefCell::new(None));
        let (answer, calls) = (answered.clone(), self.calls.clone());
        let send = async move {
            *answer.borrow_mut() = Some(calls.call::<C>(command).await?);
            Ok(())
        };
        let pressed = self.synced.press(stored, send.boxed_local());
        async move {
            pressed.await?;
            answered.borrow_mut().take().ok_or_else(Failed::not_sent)
        }
        .boxed_local()
    }
}
