//! The `devices` area (packages/runtime/src/api/devices.ts): who a connection is to the workspace, and what the
//! workspace has.

use althar_protocol::Caller;
use althar_protocol::rules::{Workspace, is_admin};
use althar_rt_reach::identities::Registration;
use althar_rt_reach::relay::reaches::Reach;
use althar_rt_read::feed;
use althar_rt_store::Instance;
use althar_wire::API_VERSION;
use althar_wire::generated::calls::CALLS;
use althar_wire::generated::{
    ClientRole, ConnectionInfo, GetPairingStatusPayload, IssueDevicePairingPayload,
    IssueDevicePairingSuccess, NewRelayKeyPayload, PairingCodeMade, PairingStatus, PhoneAccess,
    RegisterClientDevicePayload, RegisteredClient, RelayReach, ReportUnreachedPayload,
    RevokeClientDevicePayload, RevokeConnectionDevicePayload, SetPhoneAccessPayload,
    SetRelayReachPayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::commanded::Commanded;
use crate::errors::{reach_failed, read_failed};
use crate::reach_words::relay_problem;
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
        calls: calls_of(&caller, &reading.instance),
        has: Some(CALLS.iter().map(|rules| rules.tag.to_owned()).collect()),
        // Where the workspace can be reached away from its network, so a device paired before its relay was on learns it.
        relays: Some(services.pairings.relays()).filter(|relays| !relays.is_empty()),
        projections: Some(
            PROJECTIONS
                .iter()
                .map(|(kind, number)| ((*kind).to_owned(), *number))
                .collect(),
        ),
        extra: Default::default(),
    })
}

/// The calls a connection may make where its role allows fewer than all, by what each call's rules say: a socket's, and a
/// paired window's, which makes every one but its workspace's computer's own.
fn calls_of(caller: &Caller, instance: &Instance) -> Option<Vec<String>> {
    let role = &caller.identity.role;
    let workspace = Workspace {
        person_id: instance.person_id.clone(),
        device_id: instance.device_id.clone(),
    };
    let admin = caller.admin_listener && is_admin(&caller.identity, &workspace);
    let may = CALLS.iter().filter(|rules| match role {
        ClientRole::Socket => rules.socket,
        _ => !rules.here,
    });
    let may = may.filter(|rules| admin || !rules.admin);
    matches!(role, ClientRole::Socket | ClientRole::PairedDevice)
        .then(|| may.map(|rules| rules.tag.to_owned()).collect())
}

/// `IssueDevicePairing`: a code made elsewhere, as `althar-host` makes one, taken by its hash.
pub async fn issue_device_pairing(
    asked: Commanded<IssueDevicePairingPayload>,
) -> Answered<IssueDevicePairingSuccess> {
    let issued = asked.services.pairings.issue(&asked.payload.token_hash);
    issued.map_err(reach_failed("IssueDevicePairing"))
}

/// `CreatePairingCode`.
pub async fn create_pairing_code((services, _, _): Asked<NoPayload>) -> Answered<PairingCodeMade> {
    let made = services.pairings.create();
    made.map_err(reach_failed("CreatePairingCode"))
}

/// `GetPairingStatus`.
pub async fn get_pairing_status(
    (services, _, payload): Asked<GetPairingStatusPayload>,
) -> Answered<PairingStatus> {
    let status = services.pairings.status(&payload.token_hash).await;
    status.map_err(reach_failed("GetPairingStatus"))
}

/// `GetPhoneAccess`.
pub async fn get_phone_access((services, _, _): Asked<NoPayload>) -> Answered<PhoneAccess> {
    Ok(services.pairings.access())
}

/// `SetPhoneAccess`.
pub async fn set_phone_access(asked: Commanded<SetPhoneAccessPayload>) -> Answered<PhoneAccess> {
    let access = asked.services.pairings.set_access(asked.payload.on).await;
    access.map_err(reach_failed("SetPhoneAccess"))
}

/// `RegisterClientDevice`.
pub async fn register_client_device(
    asked: Commanded<RegisterClientDevicePayload>,
) -> Answered<RegisteredClient> {
    let given = Registration {
        name: asked.payload.name.clone(),
        public_key: asked.payload.public_key.clone(),
        role: asked.payload.role,
    };
    let registered = asked.services.identities.register(&given).await;
    registered.map_err(reach_failed("RegisterClientDevice"))
}

/// `RevokeClientDevice`.
pub async fn revoke_client_device(asked: Commanded<RevokeClientDevicePayload>) -> Answered<()> {
    let revoked = asked.services.identities.revoke(&asked.payload.device_id);
    revoked.await.map_err(reach_failed("RevokeClientDevice"))
}

/// `RevokeConnectionDevice`.
pub async fn revoke_connection_device(
    asked: Commanded<RevokeConnectionDevicePayload>,
) -> Answered<()> {
    let revoked = (asked.services.pairings).revoke_connection(&asked.payload.device_id);
    revoked
        .await
        .map_err(reach_failed("RevokeConnectionDevice"))
}

fn told(reach: Reach) -> RelayReach {
    RelayReach {
        switchable: reach.switchable,
        on: reach.standing.on,
        state: reach.standing.state,
        why: reach.standing.why,
        problem: reach.standing.problem.as_ref().map(relay_problem),
        missed: reach.missed,
        extra: Default::default(),
    }
}

/// `GetRelayReach`.
pub async fn get_relay_reach((services, _, _): Asked<NoPayload>) -> Answered<RelayReach> {
    Ok(told(services.relay.read()))
}

/// `SetRelayReach`.
pub async fn set_relay_reach(asked: Commanded<SetRelayReachPayload>) -> Answered<RelayReach> {
    let reach = asked.services.relay.set(asked.payload.on).await;
    reach.map(told).map_err(reach_failed("SetRelayReach"))
}

/// `NewRelayKey`.
pub async fn new_relay_key(asked: Commanded<NewRelayKeyPayload>) -> Answered<RelayReach> {
    let reach = asked.services.relay.new_key().await;
    reach.map(told).map_err(reach_failed("NewRelayKey"))
}

/// `ReportUnreached`.
pub async fn report_unreached(asked: Commanded<ReportUnreachedPayload>) -> Answered<()> {
    let device_id = &asked.caller.identity.device_id;
    let missed = asked.services.relay.missed(device_id, asked.payload.at);
    missed.await.map_err(reach_failed("ReportUnreached"))
}
