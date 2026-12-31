import { generateKeyPairSync, randomBytes, sign, type KeyObject } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import {
  Api,
  approvalHeaders,
  approvalMessage,
  type ApproverPlatform,
  approverEnrollmentMessage,
  clientProtocol,
  emitterPort,
  type MessageSender,
} from '@althar/contracts'
import { ChangeCause } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Context, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { connection, services } from '../../../src/api/api'
import { type AttestationInput, AttestationRefused, AttestationVerifier } from '../../../src/api/clients/attestation'
import { ClientIdentities } from '../../../src/api/clients/identities'
import { Secrets } from '../../../src/connections/secrets'
import { Instance } from '../../../src/store/instance/instance'
import { androidChain, appAttestation, clientDataOf, NOW, root } from '@althar/testing/attestations'
import { fakeAgents, fakeConnectors, ROOMY } from '../../support/support'

/*
 * A phone that approves (ADR-119): its approval key enrolled by the owner's window, and a call a socket can't make
 * admitted, as the person's window would make it, by a one-use challenge the key signed. Each way it is refused, and
 * what stays as it was without one.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/** A verifier that takes every attestation but `weak`, as Android's would a phone's StrongBox key, and keeps what it was given. */
const fakeVerifier = (seen: Array<AttestationInput>) =>
  Layer.succeed(
    AttestationVerifier,
    AttestationVerifier.of({
      verify: (input) => {
        seen.push(input)
        return input.attestation[0] === 'weak'
          ? Effect.fail(new AttestationRefused({ why: 'weak' }))
          : Effect.succeed({
              protection: input.platform === 'ios' ? 'secure_enclave' : 'strongbox',
              unlock: 'biometric',
              summary: { verifiedBoot: 'Verified' },
            })
      },
      freshen: Effect.void,
    }),
  )

/** An approval key as a phone's keystore holds it: P-256, its public half as SubjectPublicKeyInfo, signatures in DER. */
const approvalKey = (namedCurve = 'P-256') => {
  const pair = generateKeyPairSync('ec', { namedCurve })
  return {
    publicKey: pair.publicKey.export({ format: 'der', type: 'spki' }).toString('base64url'),
    sign: (message: string, key: KeyObject = pair.privateKey) =>
      sign('sha256', Buffer.from(message, 'utf8'), { key, dsaEncoding: 'der' }).toString('base64url'),
    privateKey: pair.privateKey,
  }
}

const reasonOf = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
  Effect.map(Effect.flip(effect), (error) => {
    const { reason, code } = error as { readonly reason?: string; readonly code?: { readonly _tag: string; readonly why?: string } }
    return code?.why === undefined ? (code?._tag ?? reason) : `${code._tag}:${code.why}`
  })

/** One runtime, the owner's window on it, and phones paired with it as sockets from another computer. */
const workspace = (attestation?: Layer.Layer<AttestationVerifier>) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-approvals-')),
        appVersion: '0.0.0-test',
        deviceName: 'Studio Mac',
        agents: fakeAgents(),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        busy: { machine: ROOMY },
        ...(attestation === undefined ? {} : { attestation }),
      }),
    )
    const instance = Context.get(context, Instance)
    const client = (sender: MessageSender, authenticated?: Parameters<typeof connection>[2]) =>
      Effect.gen(function* () {
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        yield* Effect.forkScoped(
          Layer.launch(
            connection(
              emitterPort(channel.port1, (data) => data),
              sender,
              authenticated,
            ),
          ).pipe(Effect.provideContext(context)),
        )
        const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
        return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
      })
    const window = yield* client({ kind: 'window' })
    const phone = (name: string) =>
      Effect.gen(function* () {
        const publicKey = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x ?? ''
        const device = yield* Context.get(context, ClientIdentities).register({ name, publicKey, role: 'socket' })
        const api = yield* client(
          { kind: 'socket' },
          { workspaceId: instance.workspaceId, actorId: instance.personId, deviceId: device.deviceId, role: 'socket' },
        )
        const key = approvalKey()
        const enrolling = (
          enrollment: { readonly enrollmentId: string; readonly workspaceId: string; readonly deviceId: string; readonly nonce: string },
          options: {
            readonly platform?: ApproverPlatform
            readonly signer?: KeyObject
            readonly publicKey?: string
            readonly attestation?: string | ReadonlyArray<string>
            readonly unlock?: 'biometric' | 'passcode'
          } = {},
        ) => {
          const platform = options.platform ?? 'android'
          const publicKey = options.publicKey ?? key.publicKey
          const signature = key.sign(
            approverEnrollmentMessage({
              enrollmentId: enrollment.enrollmentId,
              workspaceId: enrollment.workspaceId,
              deviceId: enrollment.deviceId,
              nonce: enrollment.nonce,
              publicKey,
              platform,
            }),
            options.signer,
          )
          return api.EnrollApprover({
            commandId: commandId(),
            enrollmentId: enrollment.enrollmentId,
            publicKey,
            platform,
            attestation: typeof options.attestation === 'string' ? [options.attestation] : (options.attestation ?? ['chain']),
            signature,
            ...(options.unlock === undefined ? {} : { unlock: options.unlock }),
          })
        }
        /** Turned on for approvals: enrolled from a code the window made, and confirmed there. */
        const approving = Effect.gen(function* () {
          const enrolled = yield* enrolling(yield* window.CreateApproverEnrollment({ deviceId: device.deviceId }))
          return yield* window.ConfirmApprover({ commandId: commandId(), approverId: enrolled.approverId })
        })
        /** A call approved: its challenge asked for and signed, and the call sent with the signature beside it. */
        const approve = <A, E, R>(
          call: string,
          payload: object,
          send: (headers: Readonly<Record<string, string>>) => Effect.Effect<A, E, R>,
          signer?: KeyObject,
        ) =>
          Effect.gen(function* () {
            const challenge = yield* api.BeginApproval({ call, payload })
            return { challenge, sent: send(approvalHeaders(challenge.challengeId, key.sign(approvalMessage(challenge), signer))) }
          })
        return { api, deviceId: device.deviceId, key, enrolling, approving, approve }
      })
    const store = <A, E>(effect: Effect.Effect<A, E, SqlClient.SqlClient>) => effect.pipe(Effect.provideContext(context))
    return { window, phone, store, instance, identities: Context.get(context, ClientIdentities) }
  })

const sql = <A extends object>(query: (sql: SqlClient.SqlClient) => Effect.Effect<ReadonlyArray<A>, unknown>) =>
  Effect.flatMap(SqlClient.SqlClient, query)

describe("a phone's approval key", () => {
  it.effect('is enrolled by the phone from the window’s code, and approves once the window confirms it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const seen: Array<AttestationInput> = []
        const { window, phone } = yield* workspace(fakeVerifier(seen))
        const pixel = yield* phone('Pixel')
        const enrollment = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        assert.strictEqual(enrollment.deviceId, pixel.deviceId)
        const enrolled = yield* pixel.enrolling(enrollment)
        assert.deepInclude(enrolled, { deviceId: pixel.deviceId, platform: 'android', protection: 'strongbox', unlock: 'biometric' })
        assert.isNull(enrolled.confirmedAt)
        // The verifier was given the enrollment's nonce, which both platforms' attestations are made over, and the new key.
        assert.strictEqual(seen[0]?.nonce, enrollment.nonce)
        assert.strictEqual(seen[0]?.publicKey, pixel.key.publicKey)
        assert.deepStrictEqual((yield* pixel.api.GetOwnApprover({})).approver, enrolled)
        // Enrolled but not confirmed, it approves nothing; and only the owner's own lists the workspace's approvers.
        assert.strictEqual(yield* reasonOf(pixel.api.BeginApproval({ call: 'ListClientDevices', payload: {} })), 'ApprovalNotEnrolled')
        assert.strictEqual(yield* reasonOf(pixel.api.ListApprovers({})), 'Forbidden:admin')
        const confirmed = yield* window.ConfirmApprover({ commandId: commandId(), approverId: enrolled.approverId })
        assert.isNotNull(confirmed.confirmedAt)
        assert.deepStrictEqual((yield* window.ListApprovers({})).approvers, [confirmed])
        const challenge = yield* pixel.api.BeginApproval({ call: 'ListClientDevices', payload: {} })
        assert.deepInclude(challenge, {
          deviceId: pixel.deviceId,
          approverId: enrolled.approverId,
          call: 'ListClientDevices',
          commandId: '',
        })
      }),
    ),
  )

  it.effect('is refused for an enrollment used, expired, unknown or another device’s, a proof that fails, or an attestation', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const iphone = yield* phone('iPhone')
        const enrollment = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        const refused = (effect: Effect.Effect<unknown, unknown>) => reasonOf(effect)
        assert.strictEqual(
          yield* refused(pixel.enrolling({ ...enrollment, enrollmentId: `ape_${'0'.repeat(32)}` })),
          'ApproverRefused:enrollment',
        )
        // Another device can't use it, nor use it up.
        assert.strictEqual(yield* refused(iphone.enrolling(enrollment)), 'ApproverRefused:other_device')
        // A proof signed by another key, or with a key that isn't P-256, and the enrollment is gone with it.
        assert.strictEqual(yield* refused(pixel.enrolling(enrollment, { signer: approvalKey().privateKey })), 'ApproverRefused:proof')
        assert.strictEqual(yield* refused(pixel.enrolling(enrollment)), 'ApproverRefused:enrollment')
        const p384 = approvalKey('P-384')
        assert.strictEqual(
          yield* refused(
            pixel.enrolling(yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId }), {
              publicKey: p384.publicKey,
            }),
          ),
          'ApproverRefused:proof',
        )
        // An attestation that shows a key the workspace doesn't take.
        assert.strictEqual(
          yield* refused(pixel.enrolling(yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId }), { attestation: 'weak' })),
          'ApproverRefused:attestation',
        )
        // Five minutes on, a code is gone.
        const late = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        yield* TestClock.adjust('5 minutes')
        assert.strictEqual(yield* refused(pixel.enrolling(late)), 'ApproverRefused:enrollment')
        // A key another approver has.
        const enrolled = yield* pixel.enrolling(yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId }))
        assert.strictEqual(
          yield* refused(
            iphone.enrolling(yield* window.CreateApproverEnrollment({ deviceId: iphone.deviceId }), {
              publicKey: pixel.key.publicKey,
              signer: pixel.key.privateKey,
            }),
          ),
          'ApproverRefused:key_taken',
        )
        // Only the owner's own makes a code, and only for a device paired now.
        assert.strictEqual(yield* refused(pixel.api.CreateApproverEnrollment({ deviceId: pixel.deviceId })), 'Forbidden:admin')
        assert.strictEqual(yield* refused(window.CreateApproverEnrollment({ deviceId: `dev_${'7'.repeat(32)}` })), 'ApproverRefused:device')
        assert.strictEqual((yield* window.ListApprovers({})).approvers.length, 1)
        assert.strictEqual((yield* window.ListApprovers({})).approvers[0]?.approverId, enrolled.approverId)
      }),
    ),
  )

  it.effect('is enrolled by no workspace that can’t verify an attestation', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone } = yield* workspace(AttestationVerifier.unavailable)
        const pixel = yield* phone('Pixel')
        assert.strictEqual(
          yield* reasonOf(pixel.enrolling(yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId }))),
          'ApproverRefused:attestation_unavailable',
        )
      }),
    ),
  )

  it.effect('is set up from the enrollment the window made, which only its own device reads, until it is used or expires', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const iphone = yield* phone('iPhone')
        assert.isNull((yield* pixel.api.GetOwnApproverEnrollment({})).enrollment)
        const enrollment = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        assert.deepStrictEqual((yield* pixel.api.GetOwnApproverEnrollment({})).enrollment, enrollment)
        assert.isNull((yield* iphone.api.GetOwnApproverEnrollment({})).enrollment)
        yield* TestClock.adjust('5 minutes')
        assert.isNull((yield* pixel.api.GetOwnApproverEnrollment({})).enrollment)
        const again = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        assert.deepStrictEqual((yield* pixel.api.GetOwnApproverEnrollment({})).enrollment, again)
        yield* pixel.enrolling(again)
        assert.isNull((yield* pixel.api.GetOwnApproverEnrollment({})).enrollment)
      }),
    ),
  )

  it.effect('says each change to it on the feed as a change to its device', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone, store } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const iphone = yield* phone('iPhone')
        const told = (deviceId: string) =>
          Effect.map(
            store(
              sql(
                (client) => client<{ count: number }>`
                SELECT count(*) AS count FROM change_log WHERE aggregate_type = 'client_device' AND aggregate_id = ${deviceId}`,
              ),
            ),
            ([row]) => row?.count ?? 0,
          )
        const tells = <A, E, R>(deviceId: string, change: Effect.Effect<A, E, R>) =>
          Effect.gen(function* () {
            const before = yield* told(deviceId)
            const done = yield* change
            assert.isAbove(yield* told(deviceId), before)
            return done
          })
        const enrollment = yield* tells(pixel.deviceId, window.CreateApproverEnrollment({ deviceId: pixel.deviceId }))
        const enrolled = yield* tells(pixel.deviceId, pixel.enrolling(enrollment))
        yield* tells(pixel.deviceId, window.ConfirmApprover({ commandId: commandId(), approverId: enrolled.approverId }))
        yield* tells(pixel.deviceId, window.RevokeApprover({ commandId: commandId(), approverId: enrolled.approverId }))
        yield* tells(iphone.deviceId, iphone.approving)
        yield* tells(iphone.deviceId, iphone.api.RevokeOwnApprover({ commandId: commandId() }))
        yield* tells(pixel.deviceId, window.RevokeConnectionDevice({ commandId: commandId(), deviceId: pixel.deviceId }))
      }),
    ),
  )

  it.effect('names its phone’s command as what caused a change, though its connection opened inside another', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone, store } = yield* workspace(fakeVerifier([]))
        // As its listener is opened by the window's command that lets phones in, answered by now.
        const letIn = { actorId: 'act_window', commandId: commandId(), open: false }
        const pixel = yield* phone('Pixel').pipe(Effect.provideService(ChangeCause, letIn))
        const enrolled = yield* pixel.enrolling(yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId }))
        const [enrollment] = yield* store(
          sql((client) => client<{ commandId: string }>`SELECT command_id FROM api_commands WHERE method = 'EnrollApprover'`),
        )
        const [change] = yield* store(
          sql(
            (client) => client<{ commandId: string | null }>`
            SELECT k.command_id FROM change_log c LEFT JOIN change_log_causes k ON k.cursor = c.cursor
            WHERE c.aggregate_id = ${enrolled.deviceId} ORDER BY c.cursor DESC LIMIT 1`,
          ),
        )
        assert.isDefined(enrollment)
        assert.strictEqual(change?.commandId, enrollment?.commandId)
      }),
    ),
  )

  it.effect('is enrolled by the attestation each platform makes, checked to its roots', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(NOW)
        const googles = root('Test attestation root')
        const apples = root('Test App Attestation Root')
        const { window, phone } = yield* workspace(AttestationVerifier.phones({ roots: { android: [googles.der], apple: apples.der } }))
        const pixel = yield* phone('Pixel')
        const enrollment = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        const { chain } = androidChain({
          key: Buffer.from(pixel.key.publicKey, 'base64url'),
          described: { challenge: Buffer.from(enrollment.nonce, 'base64url'), securityLevel: 1, authType: 1 },
          root: googles,
        })
        // The phone's word on what unlocks its key counts for nothing on Android: the chain says the screen lock does.
        const enrolled = yield* pixel.enrolling(enrollment, { attestation: chain, unlock: 'biometric' })
        assert.deepInclude(enrolled, { platform: 'android', protection: 'tee', unlock: 'passcode' })
        const iphone = yield* phone('iPhone')
        const asked = yield* window.CreateApproverEnrollment({ deviceId: iphone.deviceId })
        const attested = appAttestation({ clientDataHash: clientDataOf(iphone.key.publicKey, asked.nonce), root: apples })
        const enrolledToo = yield* iphone.enrolling(asked, { platform: 'ios', attestation: attested.attestation, unlock: 'biometric' })
        assert.deepInclude(enrolledToo, { platform: 'ios', protection: 'secure_enclave', unlock: 'biometric' })
        // A chain made for another enrollment is refused, as is one to another root.
        const again = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        assert.strictEqual(yield* reasonOf(pixel.enrolling(again, { attestation: chain })), 'ApproverRefused:attestation')
        const other = androidChain({
          key: Buffer.from(pixel.key.publicKey, 'base64url'),
          described: { challenge: Buffer.from(enrollment.nonce, 'base64url') },
        })
        const last = yield* window.CreateApproverEnrollment({ deviceId: pixel.deviceId })
        assert.strictEqual(yield* reasonOf(pixel.enrolling(last, { attestation: other.chain })), 'ApproverRefused:attestation')
      }),
    ),
  )

  it.effect('goes with its device, and the phone turns it off itself', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone, store } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const iphone = yield* phone('iPhone')
        const first = yield* pixel.approving
        yield* iphone.approving
        yield* iphone.api.RevokeOwnApprover({ commandId: commandId() })
        assert.isNull((yield* iphone.api.GetOwnApprover({})).approver)
        yield* window.RevokeConnectionDevice({ commandId: commandId(), deviceId: pixel.deviceId })
        const rows = yield* store(
          sql((client) => client<{ id: string; revokedAt: string | null }>`SELECT id, revoked_at FROM approvers ORDER BY device_id`),
        )
        assert.isTrue(rows.every((row) => row.revokedAt !== null))
        assert.isTrue(rows.some((row) => row.id === first.approverId))
        assert.deepStrictEqual((yield* window.ListApprovers({})).approvers, [])
      }),
    ),
  )
})

describe('an approved call', () => {
  it.effect("is made as the person's own window would make it, once, from that phone", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone, store } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const approver = yield* pixel.approving
        // Without an approval, refused as a socket from another computer is.
        assert.strictEqual(yield* reasonOf(pixel.api.ListClientDevices({})), 'Forbidden:admin')
        assert.strictEqual(yield* reasonOf(pixel.api.SetPostTeamReviews({ commandId: commandId(), on: true })), 'PersonRequired:socket')
        // A call only the owner's own may make, approved.
        const listed = yield* pixel.approve('ListClientDevices', {}, (headers) =>
          RpcClient.withHeaders(pixel.api.ListClientDevices({}), headers),
        )
        assert.isTrue((yield* listed.sent).clients.some((client) => client.deviceId === pixel.deviceId))
        const code = yield* pixel.approve('CreatePairingCode', {}, (headers) =>
          RpcClient.withHeaders(pixel.api.CreatePairingCode({}), headers),
        )
        assert.notStrictEqual(yield* reasonOf(code.sent).pipe(Effect.orElseSucceed(() => 'made')), 'Forbidden:admin')
        // A command a socket may not make, approved: kept as the person's, from the phone.
        const payload = { commandId: commandId(), on: true }
        const { challenge, sent } = yield* pixel.approve('SetPostTeamReviews', payload, (headers) =>
          RpcClient.withHeaders(pixel.api.SetPostTeamReviews(payload), headers),
        )
        assert.deepInclude(challenge, { commandId: payload.commandId, approverId: approver.approverId, revision: '' })
        assert.deepStrictEqual(challenge.facts.payload, payload)
        yield* sent
        const [receipt] = yield* store(
          sql(
            (client) => client<{ role: string; deviceId: string; state: string }>`
            SELECT role, device_id, state FROM api_commands WHERE command_id = ${payload.commandId}`,
          ),
        )
        assert.deepStrictEqual(receipt, { role: 'paired_device', deviceId: pixel.deviceId, state: 'succeeded' })
        // Sent again, by the same approval, it finds its challenge gone; without one, it is a socket's again.
        assert.strictEqual(yield* reasonOf(sent), 'ApprovalExpired')
        assert.strictEqual(yield* reasonOf(pixel.api.SetPostTeamReviews(payload)), 'PersonRequired:socket')
        // Approved again, the same command is answered from its receipt.
        const again = yield* pixel.approve('SetPostTeamReviews', payload, (headers) =>
          RpcClient.withHeaders(pixel.api.SetPostTeamReviews(payload), headers),
        )
        yield* again.sent
        // The window's own is untouched by any of it.
        yield* window.SetPostTeamReviews({ commandId: commandId(), on: false })
      }),
    ),
  )

  it.effect('is refused where its challenge expired, was another device’s, or its call, payload or signature isn’t the challenge’s', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { phone } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const iphone = yield* phone('iPhone')
        yield* pixel.approving
        yield* iphone.approving
        const set =
          (by: typeof pixel, payload: { readonly commandId: string; readonly on: boolean }) =>
          (headers: Readonly<Record<string, string>>) =>
            RpcClient.withHeaders(by.api.SetPostTeamReviews(payload), headers)
        const payload = { commandId: commandId(), on: true }

        // A minute on, it has expired.
        const late = yield* pixel.approve('SetPostTeamReviews', payload, set(pixel, payload))
        yield* TestClock.adjust('61 seconds')
        assert.strictEqual(yield* reasonOf(late.sent), 'ApprovalExpired')

        // Another device's challenge, signed by its key, sent from this one: refused, and left for its own.
        const theirs = yield* iphone.api.BeginApproval({ call: 'SetPostTeamReviews', payload })
        const signed = approvalHeaders(theirs.challengeId, iphone.key.sign(approvalMessage(theirs)))
        assert.strictEqual(yield* reasonOf(set(pixel, payload)(signed)), 'ApprovalRefused:mismatch')
        yield* set(iphone, payload)(signed)

        // Another payload than the one it was asked for: refused, and the challenge is gone.
        const other = { commandId: commandId(), on: true }
        const asked = yield* pixel.approve('SetPostTeamReviews', other, set(pixel, { ...other, on: false }))
        assert.strictEqual(yield* reasonOf(asked.sent), 'ApprovalRefused:mismatch')
        const headers = approvalHeaders(asked.challenge.challengeId, pixel.key.sign(approvalMessage(asked.challenge)))
        assert.strictEqual(yield* reasonOf(set(pixel, other)(headers)), 'ApprovalExpired')

        // Another call than the one it was asked for.
        const listing = yield* pixel.approve('ListClientDevices', {}, set(pixel, other))
        assert.strictEqual(yield* reasonOf(listing.sent), 'ApprovalRefused:mismatch')

        // A signature by another key than the approver's.
        const forged = yield* pixel.approve('SetPostTeamReviews', other, set(pixel, other), approvalKey().privateKey)
        assert.strictEqual(yield* reasonOf(forged.sent), 'ApprovalRefused:unverified')

        // A header that isn't one.
        assert.strictEqual(yield* reasonOf(set(pixel, other)({ 'x-althar-approval': 'nonsense' })), 'ApprovalRequired')
      }),
    ),
  )

  it.effect('is refused where its approver was revoked since, or what it acts on changed', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { window, phone } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const iphone = yield* phone('iPhone')
        const galaxy = yield* phone('Galaxy')
        const approver = yield* pixel.approving
        // Revoked between its challenge and its call.
        const payload = { commandId: commandId(), on: true }
        const asked = yield* pixel.approve('SetPostTeamReviews', payload, (headers) =>
          RpcClient.withHeaders(pixel.api.SetPostTeamReviews(payload), headers),
        )
        yield* window.RevokeApprover({ commandId: commandId(), approverId: approver.approverId })
        assert.strictEqual(yield* reasonOf(asked.sent), 'ApprovalNotEnrolled')
        assert.strictEqual(yield* reasonOf(pixel.api.BeginApproval({ call: 'SetPostTeamReviews', payload })), 'ApprovalNotEnrolled')

        // What it acts on changed: another phone's approver, confirmed again by the window since the challenge read it.
        yield* galaxy.approving
        const enrolled = yield* iphone.enrolling(yield* window.CreateApproverEnrollment({ deviceId: iphone.deviceId }))
        const revoke = { commandId: commandId(), approverId: enrolled.approverId }
        const stale = yield* galaxy.approve('RevokeApprover', revoke, (headers) =>
          RpcClient.withHeaders(galaxy.api.RevokeApprover(revoke), headers),
        )
        assert.strictEqual(stale.challenge.revision, `approver:${enrolled.approverId}:1`)
        yield* window.ConfirmApprover({ commandId: commandId(), approverId: enrolled.approverId })
        const refusal = yield* Effect.flip(stale.sent)
        assert.deepStrictEqual((refusal as { readonly code?: unknown }).code, {
          _tag: 'ApprovalStale',
          revision: `approver:${enrolled.approverId}:2`,
        })
        // Asked again, as it is now, it goes.
        const fresh = yield* galaxy.approve('RevokeApprover', revoke, (headers) =>
          RpcClient.withHeaders(galaxy.api.RevokeApprover(revoke), headers),
        )
        yield* fresh.sent
        assert.isNull((yield* iphone.api.GetOwnApprover({})).approver)
      }),
    ),
  )

  it.effect("lifts nothing that is a window's on the workspace's computer, nor what a socket makes without one", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { phone } = yield* workspace(fakeVerifier([]))
        const pixel = yield* phone('Pixel')
        const iphone = yield* phone('iPhone')
        yield* pixel.approving
        assert.strictEqual(yield* reasonOf(pixel.api.BeginApproval({ call: 'ListEditors', payload: {} })), 'WorkspaceKeeps')
        const listing = yield* pixel.api.BeginApproval({ call: 'ListClientDevices', payload: {} })
        const headers = approvalHeaders(listing.challengeId, pixel.key.sign(approvalMessage(listing)))
        assert.strictEqual(yield* reasonOf(RpcClient.withHeaders(pixel.api.ListEditors({}), headers)), 'WorkspaceKeeps')
        // Nothing was used up by it.
        yield* RpcClient.withHeaders(pixel.api.ListClientDevices({}), headers)
        assert.strictEqual(
          yield* reasonOf(pixel.api.BeginApproval({ call: 'GetConnectionInfo', payload: {} })),
          'ApprovalRefused:not_needed',
        )
        assert.strictEqual(yield* reasonOf(pixel.api.BeginApproval({ call: 'NoSuchCall', payload: {} })), 'WorkspaceLacks')
        assert.strictEqual(
          yield* reasonOf(pixel.api.BeginApproval({ call: 'SetPostTeamReviews', payload: { on: 'yes' } })),
          'ApprovalRefused:mismatch',
        )
        // A socket with no approver is refused as it was, and can't ask.
        assert.strictEqual(yield* reasonOf(iphone.api.SetPostTeamReviews({ commandId: commandId(), on: true })), 'PersonRequired:socket')
        assert.strictEqual(
          yield* reasonOf(iphone.api.BeginApproval({ call: 'SetPostTeamReviews', payload: { commandId: commandId(), on: true } })),
          'ApprovalNotEnrolled',
        )
      }),
    ),
  )
})
