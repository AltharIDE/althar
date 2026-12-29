import { Schema } from 'effect'
import { RpcGroup } from 'effect/rpc'

import { OpenLiterals } from '../versions/open'
import { canonicalJson } from '../workspaces/relayPass'
import { ClientDeviceId, WorkspaceId } from '../workspaces/identities'
import { call, ClientAuthority, command } from './rpc'

/*
 * A phone that approves (ADR-119): its approval key, enrolled by the workspace's owner, signs a one-use challenge for
 * each call the person's own window could make and a socket can't. The proof travels beside the call, in its request's
 * headers (`APPROVAL_HEADER`), never in a payload: no call's payload changes, and a workspace of an older release reads
 * no header and refuses the call as a socket's, as it did.
 */

/** The header an approved call carries: the challenge's id, a dot, and the approval key's signature over it. */
export const APPROVAL_HEADER = 'x-althar-approval'

/**
 * What an approval key signs: this, then the challenge in canonical JSON (RFC 8785), as UTF-8. The challenge's fields
 * are this version's, and only `facts` grows: a field more would be a version more, so a phone of this release signs
 * what a newer workspace checks.
 */
export const APPROVAL_DOMAIN = 'althar-approval-v1\n'

/** What an enrolling phone signs with its new approval key: this, then the enrollment it answers in canonical JSON. */
export const APPROVER_ENROLLMENT_DOMAIN = 'althar-approver-enrollment-v1\n'

/** How long a challenge is good for, and an enrollment, from when the workspace makes it. */
export const APPROVAL_LIFETIME = 60_000
export const APPROVER_ENROLLMENT_LIFETIME = 5 * 60_000

const base64url = (most: number) =>
  Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(most), Schema.isPattern(/^[A-Za-z0-9_-]+$/))
const hex = (length: number) => Schema.String.check(Schema.isPattern(new RegExp(`^[0-9a-f]{${length}}$`)))
const Instant = Schema.Int.check(Schema.isGreaterThanOrEqualTo(0))

/** A challenge's id: `apc_` and 32 hex digits. Held in the workspace's memory alone. */
export const ApprovalChallengeId = Schema.String.check(Schema.isPattern(/^apc_[0-9a-f]{32}$/))
/** An approver's id: `apr_` and 32 hex digits. */
export const ApproverId = Schema.String.check(Schema.isPattern(/^apr_[0-9a-f]{32}$/))
/** An enrollment's id: `ape_` and 32 hex digits. Held in the workspace's memory alone, for five minutes. */
export const ApproverEnrollmentId = Schema.String.check(Schema.isPattern(/^ape_[0-9a-f]{32}$/))
/** An approval key's public half: P-256, as SubjectPublicKeyInfo in DER, unpadded base64url. */
export const ApprovalPublicKey = base64url(256)
/** An ES256 signature, DER-encoded as both phones' keystores make it, unpadded base64url. */
export const ApprovalSignature = base64url(128)

/** Where an approval key lives, as enrollment proved it (ADR-119, "The approval key on each phone"). */
export const ApproverProtection = OpenLiterals(['strongbox', 'tee', 'secure_enclave', 'software'], 'unknown')
/** What unlocks each of its signatures. */
export const ApproverUnlock = OpenLiterals(['biometric', 'passcode'], 'unknown')
export const ApproverPlatform = Schema.Literals(['ios', 'android'])
export type ApproverPlatform = typeof ApproverPlatform.Type

/**
 * What a call approved acts on, read when the challenge was made: its project, task, thread, the call waiting on the
 * person, and the pull request. Each only where the call names it.
 */
export const ApprovalSubject = Schema.Struct({
  projectId: Schema.optionalKey(Schema.String),
  taskId: Schema.optionalKey(Schema.String),
  threadId: Schema.optionalKey(Schema.String),
  attentionId: Schema.optionalKey(Schema.String),
  pullRequest: Schema.optionalKey(Schema.String),
})
export type ApprovalSubject = typeof ApprovalSubject.Type

/**
 * A one-use challenge for one call from one device and approver, signed as it is (`approvalMessage`). Every field is
 * plain, so a phone reads it and writes it back byte for byte: `facts`, what the phone shows on its approval screen, as
 * data, is kept whole whatever a newer workspace puts in it.
 */
export const ApprovalChallenge = Schema.Struct({
  challengeId: ApprovalChallengeId,
  workspaceId: WorkspaceId,
  deviceId: ClientDeviceId,
  approverId: ApproverId,
  /** The call's name, and the command id it is sent with: empty for a call that isn't a command, which the challenge's id binds. */
  call: Schema.String,
  commandId: Schema.String,
  /** SHA-256, in hex, of the call's payload in canonical JSON (RFC 8785), as it is sent. */
  payloadDigest: hex(64),
  subject: ApprovalSubject,
  /** What the call acts on as it was then; empty where the workspace reads nothing for it. */
  revision: Schema.String,
  facts: Schema.Record(Schema.String, Schema.Unknown),
  /** 32 random bytes, unpadded base64url. */
  nonce: Schema.String,
  issuedAt: Instant,
  expiresAt: Instant,
})
export type ApprovalChallenge = typeof ApprovalChallenge.Type

/** The bytes an approval key signs for a challenge, as UTF-8: its fields of this version alone, whatever else the object carries. */
export const approvalMessage = (challenge: ApprovalChallenge): string =>
  APPROVAL_DOMAIN +
  canonicalJson({
    challengeId: challenge.challengeId,
    workspaceId: challenge.workspaceId,
    deviceId: challenge.deviceId,
    approverId: challenge.approverId,
    call: challenge.call,
    commandId: challenge.commandId,
    payloadDigest: challenge.payloadDigest,
    subject: challenge.subject,
    revision: challenge.revision,
    facts: challenge.facts,
    nonce: challenge.nonce,
    issuedAt: challenge.issuedAt,
    expiresAt: challenge.expiresAt,
  })

/** The header an approved call is sent with: `RpcClient.withHeaders(call, approvalHeaders(challenge.challengeId, signature))`. */
export const approvalHeaders = (challengeId: string, signature: string): Readonly<Record<string, string>> => ({
  [APPROVAL_HEADER]: `${challengeId}.${signature}`,
})

/** A call's payload as a challenge binds it, whose SHA-256 is its `payloadDigest`: its canonical JSON, as the payload is sent. */
export const approvalPayloadText = (encoded: unknown): string => canonicalJson(encoded)

/** An enrollment of an approval key for one paired device, made by the owner's window and shown to the phone as a QR code. */
export const ApproverEnrollment = Schema.Struct({
  enrollmentId: ApproverEnrollmentId,
  workspaceId: WorkspaceId,
  deviceId: ClientDeviceId,
  /** 32 random bytes, unpadded base64url: Android's attestation challenge, in what iOS's App Attest attests over, and in what the new key signs. */
  nonce: Schema.String,
  expiresAt: Instant,
})
export type ApproverEnrollment = typeof ApproverEnrollment.Type

/** What a phone proves it holds its new key by: what it signs with it, these fields alone in canonical JSON after `APPROVER_ENROLLMENT_DOMAIN`. */
export const approverEnrollmentMessage = (said: {
  readonly enrollmentId: string
  readonly workspaceId: string
  readonly deviceId: string
  readonly nonce: string
  readonly publicKey: string
  readonly platform: ApproverPlatform
}): string =>
  APPROVER_ENROLLMENT_DOMAIN +
  canonicalJson({
    enrollmentId: said.enrollmentId,
    workspaceId: said.workspaceId,
    deviceId: said.deviceId,
    nonce: said.nonce,
    publicKey: said.publicKey,
    platform: said.platform,
  })

/** An approver, as the owner's window lists it: the device, its key's fingerprint, and how enrollment proved it is kept. */
export const Approver = Schema.Struct({
  approverId: ApproverId,
  deviceId: ClientDeviceId,
  /** SHA-256 of the key's SubjectPublicKeyInfo, in hex. */
  fingerprint: hex(64),
  platform: OpenLiterals(['ios', 'android'], 'unknown'),
  protection: ApproverProtection,
  unlock: ApproverUnlock,
  enrolledAt: Schema.String,
  /** Null until the owner lets it approve (`ConfirmApprover`): until then it approves nothing. */
  confirmedAt: Schema.NullOr(Schema.String),
  revokedAt: Schema.NullOr(Schema.String),
})
export type Approver = typeof Approver.Type

/**
 * An approver's fingerprint as a person compares it, the window's against the phone's: its first sixteen hex digits, in
 * capitals, in fours ("3F2A 91C0 7B4E D215"). Both draw it from this, so they show the same.
 */
export const approverPrint = (fingerprint: string): string =>
  [0, 4, 8, 12].map((at) => fingerprint.slice(at, at + 4).toUpperCase()).join(' ')

/**
 * A phone's attestation of its approval key, each part unpadded base64url. Android: the key's certificate chain as the
 * Keystore gives it, leaf first, each DER, its challenge the enrollment's nonce's bytes. iPhone: its App Attest key's id
 * and then App Attest's attestation object (`appAttestation`), made over SHA-256 of the approval key's
 * SubjectPublicKeyInfo (DER) and then the enrollment's nonce's bytes.
 */
const Attestation = Schema.Array(base64url(65_536)).check(Schema.isMinLength(1), Schema.isMaxLength(10))

/** What an iPhone sends as its attestation: its App Attest key's id, which Apple gives in base64, said in base64url, then the object. */
export const appAttestation = (keyId: string, object: string): ReadonlyArray<string> => {
  // Its padding taken off by hand: a pattern anchored at the end would try each run of '=' again from every start.
  let end = keyId.length
  while (end > 0 && keyId[end - 1] === '=') end -= 1
  return [keyId.slice(0, end).replace(/\+/g, '-').replace(/\//g, '_'), object]
}

/**
 * Approving from a phone (ADR-119): a paired device enrolls an approval key the owner confirms, asks for a challenge for
 * one call, and sends the call with its signature beside it (`APPROVAL_HEADER`). The owner lists, confirms and revokes
 * approvers; a device sees and revokes its own.
 */
export const ApprovalsApi = RpcGroup.make(
  // A call, never a command: no receipt keeps a challenge. The payload is the call's, its command id with it for a command.
  call(
    'BeginApproval',
    { call: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(100)), payload: Schema.Unknown },
    ApprovalChallenge,
    { socket: true },
  ),
  // A call: the enrollment is a one-use secret the QR code carries, which a receipt would keep.
  call('CreateApproverEnrollment', { deviceId: ClientDeviceId }, ApproverEnrollment, { socket: true, admin: true }),
  command(
    'EnrollApprover',
    {
      enrollmentId: ApproverEnrollmentId,
      publicKey: ApprovalPublicKey,
      platform: ApproverPlatform,
      attestation: Attestation,
      signature: ApprovalSignature,
      /** What unlocks the key, as the phone says: an iPhone's is kept as it says, since nothing attests it; Android's attestation says its own. */
      unlock: Schema.optionalKey(Schema.Literals(['biometric', 'passcode'])),
    },
    Approver,
    { socket: true },
  ),
  command('ConfirmApprover', { approverId: ApproverId }, Approver, { socket: true, admin: true }),
  command('RevokeApprover', { approverId: ApproverId }, Schema.Void, { socket: true, admin: true }),
  call('ListApprovers', {}, Schema.Struct({ approvers: Schema.Array(Approver) }), { socket: true, admin: true }),
  // A device's own approver: what it sees of itself, and turning approvals off from it, with no approval (Forget this workspace).
  call('GetOwnApprover', {}, Schema.Struct({ approver: Schema.NullOr(Approver) }), { socket: true }),
  // The enrollment the owner's window made for this device, waiting and unexpired: the phone sets up approvals from it
  // without scanning anything. Only ever the caller's own.
  call('GetOwnApproverEnrollment', {}, Schema.Struct({ enrollment: Schema.NullOr(ApproverEnrollment) }), { socket: true }),
  command('RevokeOwnApprover', {}, Schema.Void, { socket: true }),
).middleware(ClientAuthority)
