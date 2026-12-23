import { createHash, createPublicKey, randomBytes, verify, type KeyObject } from 'node:crypto'

import {
  type ApiError,
  APPROVER_ENROLLMENT_LIFETIME,
  type Approver,
  type ApproverEnrollment,
  type ApproverPlatform,
  approverEnrollmentMessage,
  type ClientIdentity,
  codedError,
} from '@althar/contracts'
import { Ids, newId, now } from '@althar/domain'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { Clock, Context, Effect, Layer } from 'effect'
import { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../store/instance/instance'
import { AttestationVerifier } from './attestation'

/*
 * A phone's approvers (ADR-119): its approval key, enrolled by the workspace's owner and let approve once they confirm
 * it. The owner's window makes a one-use enrollment for one paired device, shown to it as a QR code; the phone answers
 * it with its new key's public half, its attestation, and a signature with the key, on its own connection. A device has
 * one approver at a time: a new one takes the place of the last. Revoking a device revokes its approvers
 * (`ClientIdentities.revoke`).
 *
 * Each change to an approver, and an enrollment made for a device, is said on the workspace's own log as a change to
 * its device (`client_device`, by the device's id, at the approver's revision, or the device's for an enrollment), in
 * the transaction that writes it: what lists a workspace's devices, and a device's own approver and enrollment, reads
 * them again as it does for a device paired or revoked.
 */

const MAX_ENROLLMENTS = 32
const refused = (
  why:
    | 'enrollment'
    | 'other_device'
    | 'device'
    | 'proof'
    | 'key_taken'
    | 'attestation'
    | 'attestation_unavailable'
    | 'not_found'
    | 'revoked',
) => codedError({ _tag: 'ApproverRefused', why })
const unreadable = () => codedError({ _tag: 'DeviceRefused', why: 'unreadable' }, { reason: 'IdentityUnavailable' })

/** An approval key's public half, as a key: P-256, SubjectPublicKeyInfo in DER, said in base64url the one way it can be. */
export const approvalKeyOf = (publicKey: string): KeyObject | undefined => {
  const der = Buffer.from(publicKey, 'base64url')
  if (der.toString('base64url') !== publicKey) return undefined
  try {
    const key = createPublicKey({ key: der, format: 'der', type: 'spki' })
    return key.asymmetricKeyType === 'ec' && key.asymmetricKeyDetails?.namedCurve === 'prime256v1' ? key : undefined
  } catch {
    return undefined
  }
}

/** Whether an ES256 signature, DER-encoded as both phones' keystores make it, is the key's over a message's UTF-8. */
export const signedBy = (key: KeyObject, message: string, signature: string): Effect.Effect<boolean> =>
  Effect.callback<boolean>((resume) => {
    verify('sha256', Buffer.from(message, 'utf8'), { key, dsaEncoding: 'der' }, Buffer.from(signature, 'base64url'), (error, ok) =>
      resume(Effect.succeed(error === null && ok)),
    )
  })

interface Row {
  readonly id: string
  readonly deviceId: string
  readonly publicKey: string
  readonly platform: string
  readonly protection: string
  readonly unlock: string
  readonly enrolledAt: string
  readonly confirmedAt: string | null
  readonly revokedAt: string | null
  readonly revision: number
}

const COLUMNS = 'id, device_id, public_key, platform, protection, unlock, enrolled_at, confirmed_at, revoked_at, revision'

/** An approver as a client lists it: its key by its fingerprint, the SHA-256 of its SubjectPublicKeyInfo. */
const approverOf = (row: Row): Approver => ({
  approverId: row.id,
  deviceId: row.deviceId,
  fingerprint: createHash('sha256').update(Buffer.from(row.publicKey, 'base64url')).digest('hex'),
  platform: row.platform as Approver['platform'],
  protection: row.protection as Approver['protection'],
  unlock: row.unlock as Approver['unlock'],
  enrolledAt: row.enrolledAt,
  confirmedAt: row.confirmedAt,
  revokedAt: row.revokedAt,
})

/** What a phone sends to enroll its approval key (`EnrollApprover`). */
export interface Enrolling {
  readonly enrollmentId: string
  readonly publicKey: string
  readonly platform: ApproverPlatform
  readonly attestation: ReadonlyArray<string>
  readonly signature: string
  /** What the phone says unlocks its key: kept for an iPhone's, where nothing attests it. */
  readonly unlock?: 'biometric' | 'passcode'
}

/** An approver that may approve now: confirmed, not revoked, and its device still paired. Its key, and its row's revision. */
export interface CurrentApprover {
  readonly approverId: string
  readonly key: KeyObject
  readonly revision: number
}

export class Approvers extends Context.Service<
  Approvers,
  {
    createEnrollment(by: ClientIdentity, deviceId: string): Effect.Effect<ApproverEnrollment, ApiError>
    enroll(identity: ClientIdentity, input: Enrolling): Effect.Effect<Approver, ApiError>
    confirm(approverId: string): Effect.Effect<Approver, ApiError>
    revoke(approverId: string): Effect.Effect<void, ApiError>
    revokeOwn(deviceId: string): Effect.Effect<void, ApiError>
    readonly list: Effect.Effect<ReadonlyArray<Approver>, ApiError>
    own(deviceId: string): Effect.Effect<Approver | null, ApiError>
    /** The enrollment the owner made for a device, waiting and unexpired: what the device itself sets up approvals from. */
    ownEnrollment(deviceId: string): Effect.Effect<ApproverEnrollment | null>
    /** The device's approver that may approve now, as committed: what every approved call is checked by. */
    current(deviceId: string): Effect.Effect<CurrentApprover | undefined, ApiError>
  }
>()('@althar/runtime/Approvers') {
  static readonly layer = Layer.effect(
    Approvers,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const committed = (yield* Database.ReadLane).client
      const instance = yield* Instance
      const verifier = yield* AttestationVerifier
      const random = yield* SecureRandom.SecureRandom
      const ledger = yield* Ledger
      /** An approver changed, said as a change to its device, in the transaction that writes it. */
      const told = (deviceId: string, revision: number) =>
        ledger.notify({ aggregateType: 'client_device', aggregateId: deviceId, aggregateRevision: revision })
      const enrollments = new Map<string, { readonly enrollment: ApproverEnrollment; readonly by: string }>()

      /** A device paired with the workspace now: a client device of the person's, not revoked. */
      const paired = (client: SqlClient.SqlClient, deviceId: string) =>
        Effect.map(
          client<{ deviceId: string }>`SELECT device_id FROM client_devices
            WHERE device_id = ${deviceId} AND revoked_at IS NULL AND actor_id = ${instance.personId}`,
          (rows) => rows.length > 0,
        )
      const find = (client: SqlClient.SqlClient, approverId: string) =>
        Effect.map(client<Row>`SELECT ${client.unsafe(COLUMNS)} FROM approvers WHERE id = ${approverId}`, ([row]) => row)

      const createEnrollment = (by: ClientIdentity, deviceId: string) =>
        Effect.gen(function* () {
          if (!(yield* paired(committed, deviceId))) return yield* refused('device')
          const at = yield* Clock.currentTimeMillis
          for (const [id, held] of enrollments)
            if (held.enrollment.expiresAt <= at || held.enrollment.deviceId === deviceId) enrollments.delete(id)
          if (enrollments.size >= MAX_ENROLLMENTS) return yield* refused('enrollment')
          const enrollment: ApproverEnrollment = {
            enrollmentId: `ape_${randomBytes(16).toString('hex')}`,
            workspaceId: instance.workspaceId,
            deviceId,
            nonce: randomBytes(32).toString('base64url'),
            expiresAt: at + APPROVER_ENROLLMENT_LIFETIME,
          }
          enrollments.set(enrollment.enrollmentId, { enrollment, by: by.deviceId })
          // Said as a change to the device, at its own revision, so the phone hears it has one waiting (`ownEnrollment`).
          const [device] = yield* committed<{ revision: number }>`SELECT revision FROM client_devices WHERE device_id = ${deviceId}`
          yield* told(deviceId, device?.revision ?? 1)
          // The phone answers in moments: what the verifier reads from the network is read again meanwhile, where it is old.
          yield* verifier.freshen
          return enrollment
        }).pipe(Effect.catchTag(['SqlError', 'SchemaError'], () => Effect.fail(unreadable())))

      const enroll = (identity: ClientIdentity, input: Enrolling) =>
        Effect.gen(function* () {
          const held = enrollments.get(input.enrollmentId)
          const at = yield* Clock.currentTimeMillis
          if (held === undefined || held.enrollment.expiresAt <= at) {
            enrollments.delete(input.enrollmentId)
            return yield* refused('enrollment')
          }
          // Another device can't use it up: it stays the one it was made for, until it is used or expires.
          if (held.enrollment.deviceId !== identity.deviceId) return yield* refused('other_device')
          enrollments.delete(input.enrollmentId)
          const { enrollment } = held
          if (!(yield* paired(committed, identity.deviceId))) return yield* refused('device')
          const key = approvalKeyOf(input.publicKey)
          if (key === undefined) return yield* refused('proof')
          const message = approverEnrollmentMessage({
            enrollmentId: enrollment.enrollmentId,
            workspaceId: enrollment.workspaceId,
            deviceId: enrollment.deviceId,
            nonce: enrollment.nonce,
            publicKey: input.publicKey,
            platform: input.platform,
          })
          if (!(yield* signedBy(key, message, input.signature))) return yield* refused('proof')
          const attested = yield* verifier
            .verify({
              platform: input.platform,
              attestation: input.attestation,
              publicKey: input.publicKey,
              nonce: enrollment.nonce,
              ...(input.unlock === undefined ? {} : { unlock: input.unlock }),
            })
            .pipe(
              Effect.mapError((failure) => (failure.why === 'unavailable' ? refused('attestation_unavailable') : refused('attestation'))),
            )
          // A key in software proves nothing the phone's app doesn't say: the workspace takes none (ADR-119).
          if (attested.protection === 'software') return yield* refused('attestation')
          const row = yield* Effect.gen(function* () {
            const [taken] = yield* sql<{ id: string }>`SELECT id FROM approvers WHERE public_key = ${input.publicKey}`
            if (taken !== undefined) return yield* refused('key_taken')
            const enrolledAt = yield* now
            yield* sql`UPDATE approvers SET revoked_at = ${enrolledAt}, revision = revision + 1
              WHERE device_id = ${identity.deviceId} AND revoked_at IS NULL`
            const id = yield* newId(Ids.approver).pipe(Effect.provideService(SecureRandom.SecureRandom, random))
            yield* sql`INSERT INTO approvers ${sql.insert({
              id,
              deviceId: identity.deviceId,
              publicKey: input.publicKey,
              algorithm: 'ES256',
              platform: input.platform,
              protection: attested.protection,
              unlock: attested.unlock,
              attestation: JSON.stringify(attested.summary),
              enrolledAt,
              enrolledBy: held.by,
              revision: 1,
            })}`
            yield* told(identity.deviceId, 1)
            return yield* find(sql, id)
          }).pipe(sql.withTransaction)
          if (row === undefined) return yield* unreadable()
          yield* Effect.logInfo('An approval key was enrolled', { approverId: row.id, deviceId: row.deviceId, protection: row.protection })
          return approverOf(row)
        }).pipe(Effect.catchTag(['SqlError', 'SchemaError'], () => Effect.fail(unreadable())))

      const confirm = (approverId: string) =>
        Effect.gen(function* () {
          const row = yield* Effect.gen(function* () {
            const found = yield* find(sql, approverId)
            if (found === undefined) return yield* refused('not_found')
            if (found.revokedAt !== null) return yield* refused('revoked')
            if (!(yield* paired(sql, found.deviceId))) return yield* refused('device')
            const [moved] = yield* sql<{ revision: number }>`UPDATE approvers SET confirmed_at = ${yield* now}, revision = revision + 1
              WHERE id = ${approverId} AND confirmed_at IS NULL RETURNING revision`
            if (moved !== undefined) yield* told(found.deviceId, moved.revision)
            return yield* find(sql, approverId)
          }).pipe(sql.withTransaction)
          if (row === undefined) return yield* refused('not_found')
          yield* Effect.logInfo('An approver was let approve', { approverId, deviceId: row.deviceId })
          return approverOf(row)
        }).pipe(Effect.catchTag(['SqlError', 'SchemaError'], () => Effect.fail(unreadable())))

      const revoke = (approverId: string) =>
        Effect.gen(function* () {
          const found = yield* find(sql, approverId)
          if (found === undefined) return yield* refused('not_found')
          yield* Effect.gen(function* () {
            const [moved] = yield* sql<{ revision: number }>`UPDATE approvers SET revoked_at = ${yield* now}, revision = revision + 1
              WHERE id = ${approverId} AND revoked_at IS NULL RETURNING revision`
            if (moved !== undefined) yield* told(found.deviceId, moved.revision)
          }).pipe(sql.withTransaction)
          yield* Effect.logInfo('An approver was revoked', { approverId, deviceId: found.deviceId })
        }).pipe(Effect.catchTag(['SqlError', 'SchemaError'], () => Effect.fail(unreadable())))

      const revokeOwn = (deviceId: string) =>
        Effect.gen(function* () {
          yield* Effect.gen(function* () {
            const moved = yield* sql<{ revision: number }>`UPDATE approvers SET revoked_at = ${yield* now}, revision = revision + 1
              WHERE device_id = ${deviceId} AND revoked_at IS NULL RETURNING revision`
            for (const { revision } of moved) yield* told(deviceId, revision)
          }).pipe(sql.withTransaction)
          yield* Effect.logInfo('A device turned its approvals off', { deviceId })
        }).pipe(Effect.catchTag(['SqlError', 'SchemaError'], () => Effect.fail(unreadable())))

      const list = Effect.map(
        committed<Row>`SELECT ${committed.unsafe(COLUMNS)} FROM approvers WHERE revoked_at IS NULL ORDER BY enrolled_at, id LIMIT 200`,
        (rows) => rows.map(approverOf),
      ).pipe(Effect.catchTag('SqlError', () => Effect.fail(unreadable())))

      const own = (deviceId: string) =>
        Effect.map(
          committed<Row>`SELECT ${committed.unsafe(COLUMNS)} FROM approvers WHERE device_id = ${deviceId} AND revoked_at IS NULL`,
          ([row]) => (row === undefined ? null : approverOf(row)),
        ).pipe(Effect.catchTag('SqlError', () => Effect.fail(unreadable())))

      const current = (deviceId: string) =>
        Effect.map(
          committed<{ id: string; publicKey: string; revision: number }>`SELECT a.id, a.public_key, a.revision FROM approvers a
            JOIN client_devices c ON c.device_id = a.device_id
            WHERE a.device_id = ${deviceId} AND a.revoked_at IS NULL AND a.confirmed_at IS NOT NULL
              AND c.revoked_at IS NULL AND c.actor_id = ${instance.personId}`,
          ([row]): CurrentApprover | undefined => {
            const key = row === undefined ? undefined : approvalKeyOf(row.publicKey)
            return row === undefined || key === undefined ? undefined : { approverId: row.id, key, revision: row.revision }
          },
        ).pipe(Effect.catchTag('SqlError', () => Effect.fail(unreadable())))

      const ownEnrollment = (deviceId: string) =>
        Effect.map(Clock.currentTimeMillis, (at) => {
          for (const { enrollment } of enrollments.values())
            if (enrollment.deviceId === deviceId && enrollment.expiresAt > at) return enrollment
          return null
        })

      return Approvers.of({ createEnrollment, enroll, confirm, revoke, revokeOwn, list, own, ownEnrollment, current })
    }),
  )
}
