//! The `devices` area (packages/runtime/src/api/devices.ts): who a connection is to the workspace, and what the
//! workspace has.

use althar_protocol::Caller;
use althar_rt_read::feed;
use althar_wire::API_VERSION;
use althar_wire::generated::ConnectionInfo;
use althar_wire::generated::calls::CALLS;
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::errors::read_failed;
use crate::{Asked, lane};

/// How each kind of object the feed sends is worked out (`PROJECTIONS`, packages/runtime/src/read/queries/objects.ts):
/// a client drops a kind whose number moved.
const PROJECTIONS: [(&str, i64); 3] = [("card", 1), ("item", 1), ("project", 1)];

/// `GetConnectionInfo`. It has every call the contract has, as the TypeScript says it: one not served yet is refused by
/// its answer, so a client sees which it is, rather than told this is an older workspace that lacks it.
pub async fn connection_info((services, caller, _): Asked<NoPayload>) -> Answered<ConnectionInfo> {
    let positions = services
        .queries
        .read(lane(&caller), |connection, reading| {
            // Where each log the connection may see stands now: what it watches from, after its first reads.
            Ok(feed::standing_now(connection, &reading.instance)?.1)
        })
        .await
        .map_err(read_failed("GetConnectionInfo"))?;
    let reading = &services.queries.reading;
    let Caller { identity, .. } = caller.as_ref();
    Ok(ConnectionInfo {
        identity: identity.clone(),
        host_device_id: reading.instance.device_id.clone(),
        api_version: API_VERSION,
        app_version: reading.config.app_version.clone(),
        positions,
        // Said to a socket or a paired device alone, neither of which this runtime serves yet.
        calls: None,
        has: Some(CALLS.iter().map(|rules| rules.tag.to_owned()).collect()),
        relays: None,
        projections: Some(
            PROJECTIONS
                .iter()
                .map(|(kind, number)| ((*kind).to_owned(), *number))
                .collect(),
        ),
        extra: Default::default(),
    })
}
