//! The workspace as the store and the screens reach it: althar-store's [`WorkspaceCalls`] and the screens' [`Sender`],
//! over althar-contract's [`Client`] on the window's connection to the runtime.
//!
//! The store has its own wire types, and reads what the workspace sends as JSON; the contract has the API's types.
//! Where their shapes match, what the store asks is sent as it serializes, and what the workspace answers is read as
//! the store reads it, on the connection's own thread, never the window's. Where they differ:
//!
//! - an item of a kind this client doesn't know is null, and a card's call of a kind it doesn't know is left out, as
//!   the TypeScript contract's `KnownOrNull` and `KnownArray` read them (`known`); the store keeps both as sent. An item
//!   of a known kind the contract can't read is kept, where TypeScript would fail the whole read;
//! - the store's `CollectionAsk` is one struct of optional parts, the contract's an untagged union of three: the same
//!   JSON either way;
//! - the store reads a `restarted` and a `why` as text, the contract as open literals, and keeps none of a newer
//!   workspace's fields (`extra`) beyond the objects' own JSON;
//! - the store reads only the projections of `ConnectionInfo`, and only `Changed` and `SnapshotRequired` of the feed;
//! - `WatchFrom` is sent with `live: false`, as the renderer sends it: what happens now comes on a watch of its own
//!   (wave 3);
//! - an error is the contract's `ApiError`, which the store reads as a refusal through the screens' `Failed`.
//!
//! The client is swapped as the runtime restarts (`Connected`): a call made while none is connected fails as one on a
//! closed connection does, and the store reads again and watches again once one is.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use althar_contract::{
    ApiError, AttentionRequestKind, Call, CallRules, Client, NoPayload, StreamCall, ThreadItem,
    calls,
};
use althar_screens::{Failed, Sender};
use althar_store::sync::{GetCollectionsInput, Watch, WatchFromInput, WorkspaceCalls};
use althar_store::wire::{
    CollectionsRead, ConnectionInfo, FeedPositions, HeardEvent, ObjectsWanted,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use futures_lite::stream;
use gpui_kit::BackgroundExecutor;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// How long before a command the runtime didn't answer is tried again, once, under its id (the renderer's
/// `RETRY_AFTER`).
const RETRY_AFTER: Duration = Duration::from_millis(300);

/// The client of the runtime running, while one is connected; swapped as it restarts.
#[derive(Clone, Default)]
pub struct Connected(Rc<RefCell<Option<Client>>>);

impl Connected {
    pub fn set(&self, client: Option<Client>) {
        *self.0.borrow_mut() = client;
    }

    pub fn client(&self) -> Option<Client> {
        self.0.borrow().clone()
    }
}

/// What the store calls on the workspace, over the client connected.
pub struct ContractCalls {
    pub connected: Connected,
}

fn closed() -> Failed {
    Failed(ApiError::connection_closed())
}

impl WorkspaceCalls for ContractCalls {
    type Error = Failed;

    fn get_collections(
        &self,
        input: GetCollectionsInput,
    ) -> BoxedLocal<Result<CollectionsRead, Failed>> {
        let Some(client) = self.connected.client() else {
            return async { Err(closed()) }.boxed_local();
        };
        // Sent now, read on the connection's thread.
        let answer = client.call::<ReadCollections>(input);
        async move { answer.await.map(|read| read.0).map_err(Failed) }.boxed_local()
    }

    fn watch_from(&self, input: WatchFromInput) -> Watch<Failed> {
        let Some(client) = self.connected.client() else {
            return Box::pin(stream::once(Err(closed())));
        };
        let subscription = client.subscribe::<WatchFrom>(WatchFromSent {
            positions: input.positions,
            objects: input.objects,
            live: false,
        });
        Box::pin(stream::unfold(
            subscription,
            |mut subscription| async move {
                let chunk = subscription.next_chunk().await?;
                let chunk = chunk
                    .map(|events| events.into_iter().map(|event| event.0).collect())
                    .map_err(Failed);
                Some((chunk, subscription))
            },
        ))
    }

    fn get_connection_info(&self) -> BoxedLocal<Result<ConnectionInfo, Failed>> {
        let Some(client) = self.connected.client() else {
            return async { Err(closed()) }.boxed_local();
        };
        let answer = client.call::<GetConnectionInfo>(NoPayload);
        async move { answer.await.map_err(Failed) }.boxed_local()
    }
}

/// How the window sends a command: on the client connected as it is first polled, once the press shows; tried once
/// more under its id where the runtime didn't answer, never where it said no.
pub struct Commands {
    pub connected: Connected,
    pub background: BackgroundExecutor,
}

impl Sender for Commands {
    fn command(&self, tag: &'static str, payload: Value) -> BoxedLocal<Result<(), Failed>> {
        let connected = self.connected.clone();
        let background = self.background.clone();
        async move {
            let send = |payload: Value| {
                let connected = connected.clone();
                async move {
                    let client = connected.client().ok_or_else(closed)?;
                    client
                        .connection()
                        .request::<serde::de::IgnoredAny, Value>(
                            tag,
                            payload,
                            althar_contract::Lane::Immediate,
                        )
                        .await
                        .map(|_| ())
                        .map_err(Failed)
                }
            };
            match send(payload.clone()).await {
                Err(failed) if unanswered(&failed) => {
                    background.timer(RETRY_AFTER).await;
                    send(payload).await
                }
                sent => sent,
            }
        }
        .boxed_local()
    }
}

/// The runtime didn't answer: the connection closed under the call, as when it restarts.
fn unanswered(failed: &Failed) -> bool {
    failed.0.code_name().as_deref() == Some("ConnectionClosed")
}

/// `GetCollections`, answered as the store reads it.
struct ReadCollections;

impl Call for ReadCollections {
    const RULES: CallRules = <calls::GetCollections as Call>::RULES;
    type Payload = GetCollectionsInput;
    type Success = Known<CollectionsRead>;
}

/// `WatchFrom`, heard as the store reads it.
struct WatchFrom;

impl StreamCall for WatchFrom {
    const RULES: CallRules = <calls::WatchFrom as StreamCall>::RULES;
    type Payload = WatchFromSent;
    type Chunk = Known<HeardEvent>;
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

/// What the workspace sends, read as the store reads it once what this client can't show is taken out (`known`).
struct Known<T>(T);

impl<'de, T: DeserializeOwned> Deserialize<'de> for Known<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Known<T>, D::Error> {
        let mut value = Value::deserialize(deserializer)?;
        known(&mut value);
        T::deserialize(value).map(Known).map_err(D::Error::custom)
    }
}

/// Takes out of a read or an event what this client can't show, as TypeScript's `KnownOrNull` and `KnownArray` do: an
/// item of a kind it doesn't know is null, and a card's call of a kind it doesn't know is left out. The objects are a
/// read's collections' members, or a change's objects.
pub fn known(value: &mut Value) {
    if let Some(collections) = value.get_mut("collections").and_then(Value::as_array_mut) {
        for collection in collections {
            if let Some(members) = collection.get_mut("members") {
                known_objects(members);
            }
        }
    }
    if let Some(objects) = value.get_mut("objects") {
        known_objects(objects);
    }
}

fn known_objects(objects: &mut Value) {
    let Some(objects) = objects.as_array_mut() else {
        return;
    };
    for object in objects {
        match object.get("kind").and_then(Value::as_str) {
            Some("item") => {
                if let Some(item) = object.get_mut("item")
                    && !item.is_null()
                    && matches!(ThreadItem::deserialize(&*item), Ok(ThreadItem::Unknown(_)))
                {
                    *item = Value::Null;
                }
            }
            Some("card") => {
                if let Some(calls) = object.get_mut("calls").and_then(Value::as_array_mut) {
                    calls.retain(|call| {
                        call.get("kind")
                            .is_some_and(|kind| AttentionRequestKind::deserialize(kind).is_ok())
                    });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(kind: &str) -> Value {
        json!({ "kind": "item", "id": "i", "threadId": "t", "at": 1, "item": { "kind": kind } })
    }

    #[test]
    fn an_item_of_a_kind_this_client_doesnt_know_is_null() {
        let mut read = json!({
            "collections": [{ "_tag": "Range", "members": [item("a_kind_from_later"), item("user_message")] }]
        });
        known(&mut read);
        let members = &read["collections"][0]["members"];
        assert_eq!(members[0]["item"], Value::Null);
        assert_eq!(
            members[1]["item"]["kind"], "user_message",
            "a known kind is kept, even unread"
        );
    }

    #[test]
    fn a_changes_objects_are_taken_out_too_and_a_cards_unknown_calls_left_out() {
        let mut event = json!({
            "_tag": "Changed",
            "objects": [
                item("a_kind_from_later"),
                { "kind": "card", "id": "c", "calls": [{ "kind": "question" }, { "kind": "a_call_from_later" }] },
            ]
        });
        known(&mut event);
        assert_eq!(event["objects"][0]["item"], Value::Null);
        assert_eq!(
            event["objects"][1]["calls"],
            json!([{ "kind": "question" }])
        );
    }

    #[test]
    fn reads_as_the_store_reads() {
        let read: Known<HeardEvent> = serde_json::from_value(json!({
            "_tag": "Changed", "cursor": 3, "log": "l", "sequence": 2, "checkpoint": "c",
            "aggregateType": "thread", "aggregateId": "t", "projectId": null, "threadId": "t",
            "objects": [item("a_kind_from_later")]
        }))
        .unwrap();
        let HeardEvent::Changed(changed) = read.0 else {
            panic!("a change");
        };
        let objects = changed.objects.unwrap();
        assert_eq!(objects.len(), 1);
    }
}
