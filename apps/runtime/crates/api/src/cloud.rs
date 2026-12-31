//! The `cloud` area (packages/runtime/src/api/cloud.ts): this computer's Althar account, in Althar Cloud: who is signed in,
//! signing in by a code the browser confirms, and out; and, signed in, the account itself: the profile and picture, the ways in,
//! where they're signed in, and deleting it.

use althar_rt_store::artifacts::handed::decoded;
use althar_wire::generated::{
    CancelCloudDeletionPayload, CancelCloudSignInPayload, ChangeCloudProfilePayload, CloudAccount,
    CloudPerson, CloudPlace, CloudSignInState, CloudSignInWays, ConfirmCloudIdentityPayload,
    ConfirmCloudIdentitySuccess, EndCloudPlacePayload, GetCloudSignInPayload,
    PutCloudEndingAsidePayload, RemoveCloudPasskeyPayload, RemoveCloudPicturePayload,
    ScheduleCloudDeletionPayload, ScheduleCloudDeletionSuccess, SetCloudPicturePayload,
    SignOutOfCloudPayload, StartCloudSignInPayload, StartCloudSignInSuccess,
    UnlinkCloudProviderPayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::cloud_refused;

/// `GetCloudAccount`.
pub async fn get_cloud_account((services, _, _): Asked<NoPayload>) -> Answered<CloudAccount> {
    Ok(services.cloud.account().await)
}

/// `StartCloudSignIn`.
pub async fn start_cloud_sign_in(
    asked: Commanded<StartCloudSignInPayload>,
) -> Answered<StartCloudSignInSuccess> {
    let (flow_id, state) = asked.services.cloud.start().await;
    Ok(StartCloudSignInSuccess {
        flow_id,
        state,
        extra: Default::default(),
    })
}

/// `GetCloudSignIn`.
pub async fn get_cloud_sign_in(
    (services, _, payload): Asked<GetCloudSignInPayload>,
) -> Answered<CloudSignInState> {
    Ok(services.cloud.sign_in_stands(&payload.flow_id))
}

/// `CancelCloudSignIn`.
pub async fn cancel_cloud_sign_in(asked: Commanded<CancelCloudSignInPayload>) -> Answered<()> {
    asked.services.cloud.cancel(&asked.payload.flow_id).await;
    Ok(())
}

/// `SignOutOfCloud`.
pub async fn sign_out_of_cloud(asked: Commanded<SignOutOfCloudPayload>) -> Answered<()> {
    asked.services.cloud.sign_out().await;
    Ok(())
}

/// `PutCloudEndingAside`.
pub async fn put_cloud_ending_aside(asked: Commanded<PutCloudEndingAsidePayload>) -> Answered<()> {
    asked.services.cloud.put_ending_aside().await;
    Ok(())
}

/// `ChangeCloudProfile`.
pub async fn change_cloud_profile(
    asked: Commanded<ChangeCloudProfilePayload>,
) -> Answered<CloudPerson> {
    let ChangeCloudProfilePayload { name, handle, .. } = &asked.payload;
    let changed = (asked.services.cloud).change_profile(name.as_deref(), handle.as_deref());
    changed.await.map_err(cloud_refused)
}

/// `SetCloudPicture`.
pub async fn set_cloud_picture(asked: Commanded<SetCloudPicturePayload>) -> Answered<CloudPerson> {
    let picture = decoded(&asked.payload.body_base64);
    let set = asked.services.cloud.set_picture(picture).await;
    set.map_err(cloud_refused)
}

/// `RemoveCloudPicture`.
pub async fn remove_cloud_picture(
    asked: Commanded<RemoveCloudPicturePayload>,
) -> Answered<CloudPerson> {
    let removed = asked.services.cloud.remove_picture().await;
    removed.map_err(cloud_refused)
}

/// `GetCloudSignInWays`.
pub async fn get_cloud_sign_in_ways(
    (services, _, _): Asked<NoPayload>,
) -> Answered<CloudSignInWays> {
    services.cloud.ways().await.map_err(cloud_refused)
}

/// `RemoveCloudPasskey`.
pub async fn remove_cloud_passkey(asked: Commanded<RemoveCloudPasskeyPayload>) -> Answered<()> {
    let RemoveCloudPasskeyPayload {
        passkey_id,
        account,
        ..
    } = &asked.payload;
    let removed = (asked.services.cloud).remove_passkey(passkey_id, account.as_deref());
    removed.await.map_err(cloud_refused)
}

/// `UnlinkCloudProvider`.
pub async fn unlink_cloud_provider(asked: Commanded<UnlinkCloudProviderPayload>) -> Answered<()> {
    let UnlinkCloudProviderPayload {
        provider, account, ..
    } = asked.payload;
    let unlinked = (asked.services.cloud).unlink_provider(provider, account.as_deref());
    unlinked.await.map_err(cloud_refused)
}

/// `GetCloudPlaces`.
pub async fn get_cloud_places((services, _, _): Asked<NoPayload>) -> Answered<Vec<CloudPlace>> {
    services.cloud.places().await.map_err(cloud_refused)
}

/// `EndCloudPlace`.
pub async fn end_cloud_place(asked: Commanded<EndCloudPlacePayload>) -> Answered<()> {
    let ended = asked.services.cloud.end_place(&asked.payload.place_id);
    ended.await.map_err(cloud_refused)
}

/// `ConfirmCloudIdentity`.
pub async fn confirm_cloud_identity(
    asked: Commanded<ConfirmCloudIdentityPayload>,
) -> Answered<ConfirmCloudIdentitySuccess> {
    let page = asked.services.cloud.confirm().await;
    Ok(ConfirmCloudIdentitySuccess {
        page: page.map_err(cloud_refused)?,
        ..Default::default()
    })
}

/// `ScheduleCloudDeletion`.
pub async fn schedule_cloud_deletion(
    asked: Commanded<ScheduleCloudDeletionPayload>,
) -> Answered<ScheduleCloudDeletionSuccess> {
    let account = asked.payload.account.as_deref();
    let scheduled = asked.services.cloud.schedule_deletion(account).await;
    Ok(ScheduleCloudDeletionSuccess {
        due_at: scheduled.map_err(cloud_refused)?,
        ..Default::default()
    })
}

/// `CancelCloudDeletion`.
pub async fn cancel_cloud_deletion(asked: Commanded<CancelCloudDeletionPayload>) -> Answered<()> {
    let cancelled = asked.services.cloud.cancel_deletion().await;
    cancelled.map_err(cloud_refused)
}
