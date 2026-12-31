//! Approving from a phone (packages/runtime/src/api/approvals.ts; ADR-119): a challenge for one call, enrolling an approval
//! key, and the owner's confirming, listing and revoking approvers; a device's own approver, which it sees and turns off itself.

use althar_rt_reach::approvals::approvers::Enrolling;
use althar_rt_reach::approvals::attestation::{Platform, Unlock};
use althar_wire::generated::{
    ApprovalChallenge, Approver, ApproverEnrollment, ApproverPlatform, BeginApprovalPayload,
    ConfirmApproverPayload, CreateApproverEnrollmentPayload, EnrollApproverPayload,
    EnrollApproverPayloadUnlock, GetOwnApproverEnrollmentSuccess, GetOwnApproverSuccess,
    ListApproversSuccess, RevokeApproverPayload, RevokeOwnApproverPayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::reach_failed;

/// `BeginApproval`.
pub async fn begin_approval(
    (services, caller, payload): Asked<BeginApprovalPayload>,
) -> Answered<ApprovalChallenge> {
    let (identity, listener) = (&caller.identity, caller.admin_listener);
    let BeginApprovalPayload { call, payload, .. } = &payload;
    let begun = (services.approvals).begin(identity, listener, call, payload);
    begun.await.map_err(reach_failed("BeginApproval"))
}

/// `CreateApproverEnrollment`.
pub async fn create_approver_enrollment(
    (services, caller, payload): Asked<CreateApproverEnrollmentPayload>,
) -> Answered<ApproverEnrollment> {
    let made = (services.approvers).create_enrollment(&caller.identity, &payload.device_id);
    (made.await).map_err(reach_failed("CreateApproverEnrollment"))
}

/// `EnrollApprover`.
pub async fn enroll_approver(asked: Commanded<EnrollApproverPayload>) -> Answered<Approver> {
    let given = asked.payload;
    let enrolling = Enrolling {
        enrollment_id: given.enrollment_id,
        public_key: given.public_key,
        platform: match given.platform {
            ApproverPlatform::Ios => Platform::Ios,
            ApproverPlatform::Android => Platform::Android,
        },
        attestation: given.attestation,
        signature: given.signature,
        unlock: given.unlock.map(|unlock| match unlock {
            EnrollApproverPayloadUnlock::Biometric => Unlock::Biometric,
            EnrollApproverPayloadUnlock::Passcode => Unlock::Passcode,
        }),
    };
    let enrolled = (asked.services.approvers).enroll(&asked.caller.identity, enrolling);
    enrolled.await.map_err(reach_failed("EnrollApprover"))
}

/// `ConfirmApprover`.
pub async fn confirm_approver(asked: Commanded<ConfirmApproverPayload>) -> Answered<Approver> {
    let confirmed = (asked.services.approvers).confirm(&asked.payload.approver_id);
    confirmed.await.map_err(reach_failed("ConfirmApprover"))
}

/// `RevokeApprover`.
pub async fn revoke_approver(asked: Commanded<RevokeApproverPayload>) -> Answered<()> {
    let revoked = (asked.services.approvers).revoke(&asked.payload.approver_id);
    revoked.await.map_err(reach_failed("RevokeApprover"))
}

/// `ListApprovers`.
pub async fn list_approvers((services, _, _): Asked<NoPayload>) -> Answered<ListApproversSuccess> {
    let approvers = services.approvers.list().await;
    Ok(ListApproversSuccess {
        approvers: approvers.map_err(reach_failed("ListApprovers"))?,
        ..Default::default()
    })
}

/// `GetOwnApprover`.
pub async fn get_own_approver(
    (services, caller, _): Asked<NoPayload>,
) -> Answered<GetOwnApproverSuccess> {
    let approver = services.approvers.own(&caller.identity.device_id).await;
    Ok(GetOwnApproverSuccess {
        approver: approver.map_err(reach_failed("GetOwnApprover"))?,
        ..Default::default()
    })
}

/// `GetOwnApproverEnrollment`.
pub async fn get_own_approver_enrollment(
    (services, caller, _): Asked<NoPayload>,
) -> Answered<GetOwnApproverEnrollmentSuccess> {
    Ok(GetOwnApproverEnrollmentSuccess {
        enrollment: (services.approvers).own_enrollment(&caller.identity.device_id),
        ..Default::default()
    })
}

/// `RevokeOwnApprover`.
pub async fn revoke_own_approver(asked: Commanded<RevokeOwnApproverPayload>) -> Answered<()> {
    let revoked = (asked.services.approvers).revoke_own(&asked.caller.identity.device_id);
    revoked.await.map_err(reach_failed("RevokeOwnApprover"))
}
