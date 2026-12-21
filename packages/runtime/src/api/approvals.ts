import type { ApiHandlers } from '@althar/contracts'
import { Effect } from 'effect'

import { AdminListener } from '../store/instance/clientContext'
import { ApprovalChallenges } from './clients/approvalChallenges'
import { Approvers } from './clients/approvers'
import type { ApiKit } from './kit'

/**
 * Approving from a phone (ADR-119): a challenge for one call, enrolling an approval key, and the owner's confirming,
 * listing and revoking approvers; a device's own approver, which it sees and turns off itself.
 */
export const approvalsHandlers = ({ identity, api }: ApiKit) =>
  Effect.gen(function* () {
    const approvers = yield* Approvers
    const challenges = yield* ApprovalChallenges
    const listener = yield* AdminListener
    return {
      BeginApproval: ({ call, payload }) => api(challenges.begin(identity, listener, call, payload)),
      CreateApproverEnrollment: ({ deviceId }) => api(approvers.createEnrollment(identity, deviceId)),
      EnrollApprover: ({ enrollmentId, publicKey, platform, attestation, signature, unlock }) =>
        api(
          approvers.enroll(identity, {
            enrollmentId,
            publicKey,
            platform,
            attestation,
            signature,
            ...(unlock === undefined ? {} : { unlock }),
          }),
        ),
      ConfirmApprover: ({ approverId }) => api(approvers.confirm(approverId)),
      RevokeApprover: ({ approverId }) => api(approvers.revoke(approverId)),
      ListApprovers: () => api(Effect.map(approvers.list, (list) => ({ approvers: list }))),
      GetOwnApprover: () => api(Effect.map(approvers.own(identity.deviceId), (approver) => ({ approver }))),
      GetOwnApproverEnrollment: () => api(Effect.map(approvers.ownEnrollment(identity.deviceId), (enrollment) => ({ enrollment }))),
      RevokeOwnApprover: () => api(approvers.revokeOwn(identity.deviceId)),
    } satisfies Partial<ApiHandlers>
  })
