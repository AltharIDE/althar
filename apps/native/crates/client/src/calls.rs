//! A workspace as its store and its presses reach it: althar-store's [`WorkspaceCalls`] and the client's [`Sender`], over
//! althar-contract's [`Client`] on the workspace's connection ([`Connected`]).
//!
//! The store has its own wire types, which decode what the workspace sends as the contract's schemas do (what a newer
//! workspace may send that this client doesn't know, null or left out); the contract has the API's types. What the
//! store asks is sent as it serializes, and what the workspace answers is read as the store reads it, on the
//! connection's own thread, never the window's. Where their shapes differ:
//!
//! - the store's `CollectionAsk` is one struct of optional parts, the contract's an untagged union of three: the same
//!   JSON either way;
//! - the store reads only the projections of `ConnectionInfo`, and only `Changed` and `SnapshotRequired` of the feed;
//! - `WatchFrom` is sent with `live: false`, as the renderer sends it: what happens now comes on a watch of its own
//!   (wave 3);
//! - an error is the contract's `ApiError`, which the store reads as a refusal through `Failed`.
//!
//! The client is swapped as the connection is made again (`Connected`): a call made while none is open fails as one
//! that never left, and the store reads again and watches again once one is.

use std::rc::Rc;

use althar_contract::{Call, CallRules, Lane, NoPayload, StreamCall, calls};
use althar_store::sync::{Clock, GetCollectionsInput, Watch, WatchFromInput, WorkspaceCalls};
use althar_store::wire::{
    CollectionsRead, ConnectionInfo, FeedPositions, HeardEvent, ObjectsWanted,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use futures_lite::stream;
use serde::Serialize;
use serde_json::Value;

use crate::connected::Connected;
use crate::errors::Failed;
use crate::reads::FeedLink;
use crate::workspace::Sender;
use althar_store::wire::Failure as _;

/// How long before a command the runtime didn't answer is tried again, once, under its id (the renderer's
/// `RETRY_AFTER`), in milliseconds.
pub const RETRY_AFTER: u64 = 300;

/// What the store calls on a workspace, over its connection's client.
pub struct ContractCalls {
    pub connected: Connected,
    /// Where the feed hears what the watch hears, once the workspace made it (`FeedLink::set`).
    pub feed: FeedLink,
}

impl WorkspaceCalls for ContractCalls {
    type Error = Failed;

    fn get_collections(
        &self,
        input: GetCollectionsInput,
    ) -> BoxedLocal<Result<CollectionsRead, Failed>> {
        let Some(client) = self.connected.client() else {
            return async { Err(Failed::not_sent()) }.boxed_local();
        };
        // Sent now, read on the connection's thread.
        let (answer, connected) = (
            client.call::<ReadCollections>(input),
            self.connected.clone(),
        );
        async move { answer.await.map_err(|error| connected.failed(error)) }.boxed_local()
    }

    fn watch_from(&self, input: WatchFromInput) -> Watch<Failed> {
        let Some(client) = self.connected.client() else {
            return Box::pin(stream::once(Err(Failed::not_sent())));
        };
        let subscription = client.subscribe::<WatchFrom>(WatchFromSent {
            positions: input.positions,
            objects: input.objects,
            live: false,
        });
        let feed = self.feed.clone();
        Box::pin(stream::unfold(subscription, move |mut subscription| {
            let feed = feed.clone();
            async move {
                let chunk = subscription.next_chunk().await?;
                let chunk = chunk.map_err(Failed::of);
                // The feed hears what the store does, as it comes: the cache beside the store is kept by it.
                match &chunk {
                    Ok(events) => feed.heard(events),
                    Err(failed)
                        if failed
                            .refusal()
                            .is_some_and(|r| r.is("SnapshotRequired", &[])) =>
                    {
                        feed.refused()
                    }
                    Err(_) => {}
                }
                Some((chunk, subscription))
            }
        }))
    }

    fn get_connection_info(&self) -> BoxedLocal<Result<ConnectionInfo, Failed>> {
        let Some(client) = self.connected.client() else {
            return async { Err(Failed::not_sent()) }.boxed_local();
        };
        let answer = client.call::<GetConnectionInfo>(NoPayload);
        async move { answer.await.map_err(Failed::of) }.boxed_local()
    }
}

/// How a workspace's commands are sent: on its connection's client as the command is first polled, once its press
/// shows. On this computer's runtime one that got no answer, or found no connection open, is tried once more under its
/// id a moment later, and the runtime answers the second from the first one's receipt rather than doing it twice; one
/// the workspace refused never is. A workspace elsewhere is sent each command once (the renderer's `retryingCommand`,
/// and `connect`'s for a workspace it expects).
pub struct Commands {
    pub connected: Connected,
    /// What the wait before the second try is timed by.
    pub clock: Rc<dyn Clock>,
    /// Whether a command with no answer is tried again: this computer's runtime's are.
    pub retry: bool,
}

impl Sender for Commands {
    fn command(&self, tag: &'static str, payload: Value) -> BoxedLocal<Result<(), Failed>> {
        let connected = self.connected.clone();
        let send = move |payload: Value| send(&connected, tag, payload);
        retrying(self.clock.clone(), self.retry, payload, send)
    }
}

/// Sends a command on the connection open: refused as never sent where none is.
fn send(
    connected: &Connected,
    tag: &'static str,
    payload: Value,
) -> BoxedLocal<Result<(), Failed>> {
    let Some(client) = connected.client() else {
        return async { Err(Failed::not_sent()) }.boxed_local();
    };
    let answer =
        client
            .connection()
            .request::<serde::de::IgnoredAny, Value>(tag, payload, Lane::Immediate);
    let connected = connected.clone();
    async move {
        let done = answer.await.map(|_| ());
        done.map_err(|error| connected.failed(error))
    }
    .boxed_local()
}

/// A command under one id however often it is tried: once more, `RETRY_AFTER` later, where it got no answer and
/// `retry` says so; never where the workspace answered.
pub fn retrying(
    clock: Rc<dyn Clock>,
    retry: bool,
    payload: Value,
    send: impl Fn(Value) -> BoxedLocal<Result<(), Failed>> + 'static,
) -> BoxedLocal<Result<(), Failed>> {
    async move {
        match send(payload.clone()).await {
            Err(failed) if retry && !failed.answered() => {
                clock.sleep(RETRY_AFTER).await;
                send(payload).await
            }
            sent => sent,
        }
    }
    .boxed_local()
}

/// `GetCollections`, answered as the store reads it.
struct ReadCollections;

impl Call for ReadCollections {
    const RULES: CallRules = <calls::GetCollections as Call>::RULES;
    type Payload = GetCollectionsInput;
    type Success = CollectionsRead;
}

/// `WatchFrom`, heard as the store reads it.
struct WatchFrom;

impl StreamCall for WatchFrom {
    const RULES: CallRules = <calls::WatchFrom as StreamCall>::RULES;
    type Payload = WatchFromSent;
    type Chunk = HeardEvent;
}

#[derive(Serialize)]
struct WatchFromSent {
    positions: FeedPositions,
    objects: ObjectsWanted,
    live: bool,
}

/// `GetConnectionInfo`, of which the store reads the projections.
struct GetConnectionInfo;

impl Call for GetConnectionInfo {
    const RULES: CallRules = <calls::GetConnectionInfo as Call>::RULES;
    type Payload = NoPayload;
    type Success = ConnectionInfo;
}
