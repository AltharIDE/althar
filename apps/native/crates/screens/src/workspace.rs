//! One workspace as the screens have it: its store, kept current with it by the store's driver (`Synced`), and where
//! its commands go (`Sender`), which a screen reaches only through a press (`Workspace::press`). One for each workspace
//! the window is connected to; for now only this computer's (docs/plans/native.md, "The data layer").

use std::cell::Ref;
use std::sync::Arc;

use althar_contract::{ApiError, Call, CallKind};
use althar_store::store::{ListenerId, Snapshot, Store};
use althar_store::sync::{Busy, Driver, ReadFailed, Workspace as StoreWorkspace};
use althar_store::wire::{CollectionKey, Failure, Refusal};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::Value;

use crate::press::Press;

/// Why a call failed: the API's one error, as the workspace refused it or as the client made it of its connection.
#[derive(Clone, Debug)]
pub struct Failed(pub Box<ApiError>);

impl Failed {
    /// What a screen says of it, in words: those the workspace sent, which are the person's language's.
    pub fn words(&self) -> &str {
        &self.0.message
    }
}

impl Failure for Failed {
    fn refusal(&self) -> Option<Refusal> {
        refusal_of(&self.0)
    }
}

/// What a client decides an error by (the contract's `refusalOf`): its code's name, and its why where the code says one;
/// from a workspace that sends no code, or one this client doesn't know, its reason and why as sent.
pub fn refusal_of(error: &ApiError) -> Option<Refusal> {
    let named = error.code_name().filter(|name| name != "Unknown");
    if let Some(name) = named {
        let why = error
            .code
            .as_ref()
            .and_then(|code| serde_json::to_value(code).ok())
            .and_then(|code| code.get("why").and_then(Value::as_str).map(str::to_owned));
        return Some(Refusal { name, why });
    }
    Some(Refusal {
        name: error.reason.clone(),
        why: error.why.clone(),
    })
}

/// The store's driver, as a screen asks it, whatever workspace it keeps current with.
/// What hears the store move: from inside its update, on the window's thread.
pub type Listener = Box<dyn FnMut(&Arc<Snapshot>) + Send>;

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

    fn busy(&self) -> Busy {
        Driver::busy(self)
    }
}

/// Where a workspace's commands go: its connection's client, which sends each by its name with what it takes, and
/// tries it again where the workspace's answer didn't come back. Only a press reaches it. What it gives sends the command
/// as it is first waited on, never before: a press shows first.
pub trait Sender {
    fn command(&self, tag: &'static str, payload: Value) -> BoxedLocal<Result<(), Failed>>;
}

/// A workspace the window is connected to.
pub struct Workspace {
    /// Which it is: this computer's, for now (`HERE`).
    pub id: String,
    synced: Box<dyn Synced>,
    sender: Box<dyn Sender>,
}

/// This computer's workspace, by the id the window keeps it by until it knows the workspace's own.
pub const HERE: &str = "here";

impl Workspace {
    pub fn new(
        id: impl Into<String>,
        synced: impl Synced + 'static,
        sender: impl Sender + 'static,
    ) -> Workspace {
        Workspace {
            id: id.into(),
            synced: Box::new(synced),
            sender: Box::new(sender),
        }
    }

    /// The store, as a screen reads it and holds what it shows.
    pub fn synced(&self) -> &dyn Synced {
        self.synced.as_ref()
    }

    /// The one way a screen changes the workspace: a press shows what it does at once, its command goes after, and it
    /// is let go once what it caused arrives, or taken back where the workspace refuses it, with why for the screen to
    /// say. The send is begun only once what it shows is in the store, so nothing waits on it to show.
    pub fn press<C: Call>(&self, press: Press<C>) -> BoxedLocal<Result<(), Failed>> {
        debug_assert_eq!(
            C::RULES.kind,
            CallKind::Command,
            "only a command is pressed"
        );
        let (stored, command) = press.into_parts();
        let send = match serde_json::to_value(command) {
            Ok(payload) => self.sender.command(C::RULES.tag, payload),
            Err(error) => {
                let failed = Failed(ApiError::request_failed(error.to_string()));
                async move { Err(failed) }.boxed_local()
            }
        };
        self.synced.press(stored, send)
    }
}
