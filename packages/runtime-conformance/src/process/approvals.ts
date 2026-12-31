import { createECDH, createHash, createPrivateKey, createPublicKey, type KeyObject, sign } from 'node:crypto'

import {
  type ApprovalChallenge,
  approvalHeaders,
  approvalMessage,
  type ApproverEnrollment,
  approverEnrollmentMessage,
} from '@althar/contracts'
import { androidChain, type Described, root as rootOf } from '@althar/testing/attestations'

/*
 * A phone's approval key (ADR-119), as its keystore holds it: made of the phone's name, so two runtimes keep the same one,
 * enrolled with the chain an Android phone's gives, which ends in a root of the run's own, and signing challenges with it.
 */

/** What of a phone's approving a scenario says otherwise than an honest phone would. */
export interface Enrolling {
  /** What its keystore says of its key, otherwise than of one the workspace takes. */
  readonly described?: Partial<Omit<Described, 'challenge'>>
  /** The phone whose key it enrolls, as one copied, where it isn't its own. */
  readonly copies?: string
  /** The phone whose key signs, where it isn't the one enrolled. */
  readonly signedBy?: string
  /** What it sends otherwise than it signed. */
  readonly changed?: Readonly<Record<string, unknown>>
}

const keyOf = (name: string) => {
  const curve = createECDH('prime256v1')
  curve.setPrivateKey(createHash('sha256').update(`an approval key of the harness: ${name}`).digest())
  const point = curve.getPublicKey()
  const privateKey = createPrivateKey({
    key: {
      kty: 'EC',
      crv: 'P-256',
      x: point.subarray(1, 33).toString('base64url'),
      y: point.subarray(33).toString('base64url'),
      d: curve.getPrivateKey().toString('base64url'),
    },
    format: 'jwk',
  })
  return { privateKey, publicKey: createPublicKey(privateKey).export({ format: 'der', type: 'spki' }) }
}

const signature = (key: KeyObject, message: string) =>
  sign('sha256', Buffer.from(message, 'utf8'), { key, dsaEncoding: 'der' }).toString('base64url')

/** The approval keys of a run's phones, whose clock stands at `now`. */
export const approvalsOf = (now: () => number) => {
  const root = rootOf('A made-up root of the harness')
  return {
    root: root.der,
    /** What a phone sends to enroll its key, but for its command's id. */
    enrolls: (name: string, enrollment: ApproverEnrollment, { described, copies = name, signedBy = copies, changed }: Enrolling) => {
      const { publicKey } = keyOf(copies)
      const said = {
        enrollmentId: enrollment.enrollmentId,
        publicKey: publicKey.toString('base64url'),
        platform: 'android' as const,
      }
      const message = approverEnrollmentMessage({
        ...said,
        workspaceId: enrollment.workspaceId,
        deviceId: enrollment.deviceId,
        nonce: enrollment.nonce,
      })
      const challenge = Buffer.from(enrollment.nonce, 'base64url')
      return {
        ...said,
        attestation: androidChain({ key: publicKey, described: { challenge, ...described }, root, at: now() }).chain,
        signature: signature(keyOf(signedBy).privateKey, message),
        ...changed,
      }
    },
    /** The headers a call approved by a phone's key goes with. */
    approves: (name: string, challenge: ApprovalChallenge) =>
      approvalHeaders(challenge.challengeId, signature(keyOf(name).privateKey, approvalMessage(challenge))),
  }
}
