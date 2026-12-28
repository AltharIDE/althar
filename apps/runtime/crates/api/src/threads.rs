//! The `threads` area's reads of one item (packages/runtime/src/api/threads.ts), and the `collections` area's one call
//! (packages/runtime/src/api/collections.ts): how a window opens on what it shows, and keeps it.

use std::collections::HashSet;

use althar_rt_read::cards::Cards;
use althar_rt_read::collections;
use althar_rt_read::items::item_shown;
use althar_rt_read::output;
use althar_rt_store::ReadError;
use althar_wire::generated::{
    CollectionsRead, GetCollectionsPayload, GetThreadItemPayload, GetThreadItemsPayload,
    OutputText, ReadOutputPayload, ThreadItem,
};
use althar_wire::server::Answered;

use crate::errors::read_failed;
use crate::{Asked, lane};

/// `GetThreadItem`.
pub async fn get_thread_item(
    (services, caller, payload): Asked<GetThreadItemPayload>,
) -> Answered<Option<ThreadItem>> {
    let read = services
        .queries
        .read(lane(&caller), move |connection, reading| {
            let instance = &reading.instance;
            let cards = Cards::new(connection, instance)?;
            let GetThreadItemPayload {
                thread_id, item_id, ..
            } = &payload;
            item_shown(connection, instance, &cards, thread_id, item_id)
        });
    read.await.map_err(read_failed("GetThreadItem"))
}

/// `GetThreadItems`: what a burst of changes touched, in one call, the ones the thread shows. One gone since is left out on
/// its own, as one it keeps for Althar is, rather than failing the rest.
pub async fn get_thread_items(
    (services, caller, payload): Asked<GetThreadItemsPayload>,
) -> Answered<Vec<ThreadItem>> {
    let read = services
        .queries
        .read(lane(&caller), move |connection, reading| {
            let instance = &reading.instance;
            let cards = Cards::new(connection, instance)?;
            let mut asked = HashSet::new();
            let mut found = Vec::new();
            for id in payload.item_ids.iter().filter(|id| asked.insert(*id)) {
                match item_shown(connection, instance, &cards, &payload.thread_id, id) {
                    Ok(item) => found.extend(item),
                    Err(ReadError::NotFound { .. }) => {}
                    Err(error) => return Err(error),
                }
            }
            Ok(found)
        });
    read.await.map_err(read_failed("GetThreadItems"))
}

/// `GetCollections`.
pub async fn get_collections(
    (services, caller, payload): Asked<GetCollectionsPayload>,
) -> Answered<CollectionsRead> {
    let read = services
        .queries
        .read(lane(&caller), move |connection, reading| {
            collections::collections(connection, reading, &payload.collections)
        });
    read.await.map_err(read_failed("GetCollections"))
}

/// `ReadOutput`.
pub async fn read_output(
    (services, caller, payload): Asked<ReadOutputPayload>,
) -> Answered<OutputText> {
    let read = services.queries.read_kept(
        lane(&caller),
        move |connection, _| output::output(connection, &payload.thread_id, &payload.item_id),
        output::text,
    );
    read.await.map_err(read_failed("ReadOutput"))
}
