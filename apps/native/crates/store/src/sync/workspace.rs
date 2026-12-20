//! What the store needs of a workspace: collections read (`GetCollections`), the feed from where it stands
//! (`WatchFrom`), and the numbers it works each kind of object out by (`GetConnectionInfo`). A client gives it its own
//! connection's calls (`workspace_of`); a test, a workspace of its own (testing/fake_workspace.rs).

use std::pin::Pin;

use futures_lite::Stream;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde::Serialize;

use crate::store::Projections;
use crate::wire::{
    CollectionAsk, CollectionsRead, ConnectionInfo, Failure, FeedPositions, HeardEvent,
    ObjectsWanted,
};

/// The feed, as it sends it: what it heard, a batch at a time, until it ends, or fails with why.
pub type Watch<E> = Pin<Box<dyn Stream<Item = Result<Vec<HeardEvent>, E>>>>;

pub trait Workspace: 'static {
    /// Why a call failed: the workspace's refusal by a code, or something else that broke.
    type Error: Failure + Clone + 'static;
    fn get_collections(
        &self,
        asks: Vec<CollectionAsk>,
    ) -> BoxedLocal<Result<CollectionsRead, Self::Error>>;
    fn watch_from(&self, positions: FeedPositions, objects: ObjectsWanted) -> Watch<Self::Error>;
    /// None from a workspace before objects: none dropped.
    fn projections(&self) -> BoxedLocal<Result<Option<Projections>, Self::Error>>;
}

/// What `GetCollections` is given.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GetCollectionsInput {
    pub collections: Vec<CollectionAsk>,
}

/// What `WatchFrom` is given.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WatchFromInput {
    pub positions: FeedPositions,
    pub objects: ObjectsWanted,
}

/// The calls a client of the contract makes them by (its client of the API): the three the store needs.
pub trait WorkspaceCalls: 'static {
    type Error: Failure + Clone + 'static;
    fn get_collections(
        &self,
        input: GetCollectionsInput,
    ) -> BoxedLocal<Result<CollectionsRead, Self::Error>>;
    fn watch_from(&self, input: WatchFromInput) -> Watch<Self::Error>;
    fn get_connection_info(&self) -> BoxedLocal<Result<ConnectionInfo, Self::Error>>;
}

/// A workspace through the calls of its connection.
pub struct ThroughCalls<C>(pub C);

pub fn workspace_of<C: WorkspaceCalls>(calls: C) -> ThroughCalls<C> {
    ThroughCalls(calls)
}

impl<C: WorkspaceCalls> Workspace for ThroughCalls<C> {
    type Error = C::Error;

    fn get_collections(
        &self,
        asks: Vec<CollectionAsk>,
    ) -> BoxedLocal<Result<CollectionsRead, C::Error>> {
        self.0
            .get_collections(GetCollectionsInput { collections: asks })
    }

    fn watch_from(&self, positions: FeedPositions, objects: ObjectsWanted) -> Watch<C::Error> {
        self.0.watch_from(WatchFromInput { positions, objects })
    }

    fn projections(&self) -> BoxedLocal<Result<Option<Projections>, C::Error>> {
        let info = self.0.get_connection_info();
        async move { info.await.map(|info| info.projections) }.boxed_local()
    }
}
