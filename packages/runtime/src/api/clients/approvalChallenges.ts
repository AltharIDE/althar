import { randomBytes } from 'node:crypto'

import {
  Api,
  type ApiError,
  APPROVAL_HEADER,
  APPROVAL_LIFETIME,
  type ApprovalChallenge,
  approvalMessage,
  approvalPayloadText,
  type ClientIdentity,
  codedError,
  IsCommand,
  type MessageSender,
} from '@althar/contracts'
import { Database, sha256Hex } from '@althar/persistence-sqlite'
import { Clock, Context, Effect, Layer, Schema } from 'effect'
import type { Rpc } from 'effect/rpc'

import { Instance } from '../../store/instance/instance'
import { refusedBy } from '../../store/instance/clientContext'
import { boundOf } from './approvalRevisions'
import { Approvers, signedBy } from './approvers'

/*
 * A phone's approvals of one call each (ADR-119, "The challenge" and "How the workspace checks it"). A phone with an
 * approver asks for a challenge for the call it is about to make, its payload and what it acts on bound in it; it
 * signs the challenge once the person unlocks its key, and sends the call with the signature in its headers. The call's
 * middleware checks it before any handler runs, and admits the call as the person's own window would make it.
 *
 * Challenges are kept in memory, a few a device, for a minute: used once, and gone with a restart. An approval lifts
 * only what refuses a socket: a call a socket may not make, and one only the person's own clients may. What is the
 * workspace's computer's own stays a window's there.
 */

const MAX_CHALLENGES = 256
const MAX_PER_DEVICE = 4
/** The most of a payload a challenge binds, in canonical JSON. */
const MAX_PAYLOAD = 256 * 1024
const PROOF = /^(apc_[0-9a-f]{32})\.([A-Za-z0-9_-]{1,128})$/

const refused = (why: 'unverified' | 'unavailable' | 'mismatch' | 'not_needed') => codedError({ _tag: 'ApprovalRefused', why })
const expired = () => codedError({ _tag: 'ApprovalExpired' })
const notEnrolled = () => codedError({ _tag: 'ApprovalNotEnrolled' })
const unreadable = () => codedError({ _tag: 'RequestFailed' })

/** The person, as an approved call from a paired device is made: a paired device, for that call alone. */
const asPerson = (identity: ClientIdentity): ClientIdentity => ({ ...identity, role: 'paired_device' })

/** A call's payload as a challenge binds it: its canonical JSON as it is sent, and its command id, empty for a call. */
const boundPayload = (rpc: Rpc.AnyWithProps, decoded: unknown) =>
  Effect.gen(function* () {
    const encoded = yield* Schema.encodeUnknownEffect(rpc.payloadSchema as Schema.Codec<unknown, unknown>)(decoded)
    const text = approvalPayloadText(encoded)
    const said: unknown = Context.get(rpc.annotations, IsCommand) ? (decoded as { readonly commandId?: unknown }).commandId : undefined
    const commandId = typeof said === 'string' ? said : ''
    return { text, digest: sha256Hex(text), commandId }
  })

/** An approved call, ready to run: the person it is made as, who it is from, and the challenge to use up as it is admitted. */
export interface Approved {
  readonly identity: ClientIdentity
  readonly sender: MessageSender
  /** Uses the challenge up, as the call is admitted: refused where another call used it first, or it expired since. */
  readonly take: Effect.Effect<void, ApiError>
}

export class ApprovalChallenges extends Context.Service<
  ApprovalChallenges,
  {
    begin(identity: ClientIdentity, listener: boolean, call: string, payload: unknown): Effect.Effect<ApprovalChallenge, ApiError>
    /**
     * The approval a call carries, checked: none where it carries none, or its client isn't a socket, and it is refused
     * as it was. Refused where its challenge, its signature or what it acts on doesn't hold.
     */
    admit(
      identity: ClientIdentity,
      listener: boolean,
      rpc: Rpc.AnyWithProps,
      headers: Readonly<Record<string, string | undefined>>,
      payload: unknown,
    ): Effect.Effect<Approved | undefined, ApiError>
  }
>()('@althar/runtime/ApprovalChallenges') {
  static readonly layer = Layer.effect(
    ApprovalChallenges,
    Effect.gen(function* () {
      const instance = yield* Instance
      const approvers = yield* Approvers
      const committed = (yield* Database.ReadLane).client
      const challenges = new Map<string, ApprovalChallenge>()
      const sweep = (at: number) => {
        for (const [id, held] of challenges) if (held.expiresAt <= at) challenges.delete(id)
      }
      /** What an approval would let through: a call refused a socket, and none that stays a window's on this computer. */
      const lifted = (rpc: Rpc.AnyWithProps, identity: ClientIdentity, listener: boolean) =>
        Effect.gen(function* () {
          const refused = refusedBy(rpc.annotations, identity, instance, listener)
          if (refused === undefined) return false
          const still = refusedBy(rpc.annotations, asPerson(identity), instance, listener)
          if (still === 'here') return yield* codedError({ _tag: 'WorkspaceKeeps', call: rpc._tag }, { detail: rpc._tag })
          if (still !== undefined) return yield* codedError({ _tag: 'Forbidden', why: 'admin' })
          return true
        })

      const begin = (identity: ClientIdentity, listener: boolean, call: string, payload: unknown) =>
        Effect.gen(function* () {
          const rpc = Api.requests.get(call) as Rpc.AnyWithProps | undefined
          if (rpc === undefined) return yield* codedError({ _tag: 'WorkspaceLacks', call }, { reason: 'WorkspaceLacks', detail: call })
          if (identity.role !== 'socket' || !(yield* lifted(rpc, identity, listener))) return yield* refused('not_needed')
          const approver = yield* approvers.current(identity.deviceId)
          if (approver === undefined) return yield* notEnrolled()
          const decoded = yield* Schema.decodeUnknownEffect(rpc.payloadSchema as Schema.Codec<unknown, unknown>)(payload).pipe(
            Effect.mapError(() => refused('mismatch')),
          )
          const bound = yield* boundPayload(rpc, decoded).pipe(Effect.mapError(() => refused('mismatch')))
          if (bound.text.length > MAX_PAYLOAD) return yield* refused('mismatch')
          const { subject, revision, facts } = yield* boundOf(committed, call, decoded).pipe(Effect.mapError(unreadable))
          const at = yield* Clock.currentTimeMillis
          sweep(at)
          // A device's newest few: an older one it asked for and never sent goes first.
          const its = [...challenges.values()].filter((held) => held.deviceId === identity.deviceId)
          for (const held of its.slice(0, Math.max(0, its.length - MAX_PER_DEVICE + 1))) challenges.delete(held.challengeId)
          if (challenges.size >= MAX_CHALLENGES) return yield* refused('unavailable')
          const challenge: ApprovalChallenge = {
            challengeId: `apc_${randomBytes(16).toString('hex')}`,
            workspaceId: instance.workspaceId,
            deviceId: identity.deviceId,
            approverId: approver.approverId,
            call,
            commandId: bound.commandId,
            payloadDigest: bound.digest,
            subject,
            revision,
            facts: { ...facts, payload: JSON.parse(bound.text) as unknown },
            nonce: randomBytes(32).toString('base64url'),
            issuedAt: at,
            expiresAt: at + APPROVAL_LIFETIME,
          }
          challenges.set(challenge.challengeId, challenge)
          return challenge
        })

      const admit = (
        identity: ClientIdentity,
        listener: boolean,
        rpc: Rpc.AnyWithProps,
        headers: Readonly<Record<string, string | undefined>>,
        payload: unknown,
      ) =>
        Effect.gen(function* () {
          const said = headers[APPROVAL_HEADER]
          if (said === undefined || identity.role !== 'socket') return undefined
          const proof = PROOF.exec(said)
          if (proof === null) return yield* codedError({ _tag: 'ApprovalRequired' })
          const [, challengeId = '', signature = ''] = proof
          // What stays a window's on this computer is refused as it was, whatever approved it, and uses nothing up.
          if (!(yield* lifted(rpc, identity, listener))) return undefined
          const held = challenges.get(challengeId)
          const at = yield* Clock.currentTimeMillis
          if (held === undefined || held.expiresAt <= at) {
            challenges.delete(challengeId)
            return yield* expired()
          }
          // Another device's challenge: refused, and left for its own device, as a guess at an id is.
          if (held.deviceId !== identity.deviceId || held.workspaceId !== instance.workspaceId) return yield* refused('mismatch')
          // From here, one try: a challenge that fails once is gone, so a signature can't be tried again on it.
          const checked = Effect.gen(function* () {
            const approver = yield* approvers.current(identity.deviceId)
            if (approver === undefined || approver.approverId !== held.approverId) return yield* notEnrolled()
            const bound = yield* boundPayload(rpc, payload).pipe(Effect.mapError(() => refused('mismatch')))
            if (held.call !== rpc._tag || held.commandId !== bound.commandId || held.payloadDigest !== bound.digest)
              return yield* refused('mismatch')
            if (!(yield* signedBy(approver.key, approvalMessage(held), signature))) return yield* refused('unverified')
            const { revision } = yield* boundOf(committed, rpc._tag, payload).pipe(Effect.mapError(unreadable))
            if (revision !== held.revision) return yield* codedError({ _tag: 'ApprovalStale', revision })
          }).pipe(Effect.tapError(() => Effect.sync(() => challenges.delete(challengeId))))
          yield* checked
          const take = Effect.suspend(() =>
            Effect.flatMap(Clock.currentTimeMillis, (now) => {
              if (challenges.get(challengeId) !== held || held.expiresAt <= now) return Effect.fail(expired())
              challenges.delete(challengeId)
              return Effect.logInfo('A call was approved from a phone', {
                call: held.call,
                deviceId: held.deviceId,
                approverId: held.approverId,
                challengeId,
              })
            }),
          )
          return {
            identity: asPerson(identity),
            sender: { kind: 'paired_device', deviceId: identity.deviceId, approverId: held.approverId, challengeId },
            take,
          } satisfies Approved
        })

      return ApprovalChallenges.of({ begin, admit })
    }),
  )
}
