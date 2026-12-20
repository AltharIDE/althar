import { randomBytes, webcrypto } from 'node:crypto'

import {
  API_VERSION,
  ApiError,
  ClientChallenge,
  ClientListOptions,
  type ClientPage,
  type ClientIdentity,
  ClientName,
  ClientPublicKey,
  ClientSignature,
  type RegisteredClient,
  clientChallengeMessage,
  codedError,
} from '@althar/contracts'
import { Ids, newId, now } from '@althar/domain'
import { Clock, Context, Deferred, Effect, Layer, PubSub, Schema, Stream, type Scope } from 'effect'
import { SecureRandom } from 'effect/crypto'
import { SqlClient } from 'effect/sql'
import { Database, Ledger } from '@althar/persistence-sqlite'

import { Instance } from '../../store/instance/instance'

const AUTHENTICATION_WINDOW = 30_000
const MAX_CHALLENGES = 512
const MAX_CHALLENGES_PER_DEVICE = 8
const MAX_CLIENTS = 100
const authenticationFailed = () => codedError({ _tag: 'DeviceRefused', why: 'unauthenticated' }, { reason: 'AuthenticationFailed' })
const storageFailed = () => codedError({ _tag: 'DeviceRefused', why: 'unreadable' }, { reason: 'IdentityUnavailable' })

interface Registration {
  readonly name: string
  readonly publicKey: string
  readonly role: 'paired_device' | 'socket'
}

/** A device's name and key as given, checked: an Ed25519 public key, raw, in base64url, said the one way it can be. */
const checkedDevice = (input: { readonly name: string; readonly publicKey: string }) =>
  Effect.gen(function* () {
    const publicKey = yield* Schema.decodeUnknownEffect(ClientPublicKey)(input.publicKey).pipe(Effect.mapError(authenticationFailed))
    const name = yield* Schema.decodeUnknownEffect(ClientName)(input.name.trim()).pipe(Effect.mapError(authenticationFailed))
    if (Buffer.from(publicKey, 'base64url').toString('base64url') !== publicKey) return yield* authenticationFailed()
    yield* Effect.tryPromise({
      try: () => webcrypto.subtle.importKey('raw', Buffer.from(publicKey, 'base64url'), 'Ed25519', false, ['verify']),
      catch: authenticationFailed,
    })
    return { name, publicKey }
  })

/**
 * A device the person's, written in the transaction its caller holds and said on the workspace's own log in it
 * (docs/research/what-spans-projects.md), so every client lists the devices as they are.
 */
const addDevice = (actorId: string, device: Registration) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const deviceId = yield* newId(Ids.device)
    const createdAt = yield* now
    yield* sql`INSERT INTO devices ${sql.insert({ id: deviceId, name: device.name, createdAt })}`
    yield* sql`INSERT INTO client_devices ${sql.insert({ deviceId, actorId, publicKey: device.publicKey, role: device.role, revision: 1, createdAt })}`
    yield* (yield* Ledger).notify({ aggregateType: 'client_device', aggregateId: deviceId, aggregateRevision: 1 })
    return { ...device, deviceId, revision: 1, createdAt, revokedAt: null } satisfies RegisteredClient
  })

/**
 * Why a window's key isn't enrolled as the workspace's owner: the workspace has an owner, by another key (`owned`); the
 * key is another device's, or one revoked (`key_taken`); the key or its name isn't one (`bad_key`); or the store holds
 * no workspace yet (`unset`).
 */
export class OwnerRefused extends Schema.TaggedError<OwnerRefused>()('OwnerRefused', {
  why: Schema.Literals(['owned', 'key_taken', 'bad_key', 'unset']),
}) {}

/**
 * The person's window enrolled as the workspace's owner, by its key: a paired device, which is the person on the
 * workspace, as its window on this computer would be (docs/decisions/foundations.md, "A paired window is the person on
 * its workspace"). Made on a store nothing else has open, which only the host does, while the workspace's service is
 * stopped and no agent runs: never through the API, which an agent's socket reaches. Once: the same key again is the
 * same device, and a workspace with an owner refuses another's. The workspace, its owner's device, and whether it is new.
 */
export const enrollOwner = (owner: { readonly name: string; readonly publicKey: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const device = yield* checkedDevice(owner).pipe(Effect.mapError(() => new OwnerRefused({ why: 'bad_key' })))
    return yield* Effect.gen(function* () {
      const [workspace] = yield* sql<{ id: string; personId: string }>`SELECT id, person_id FROM runtime_workspaces WHERE singleton = 1`
      if (workspace === undefined) return yield* new OwnerRefused({ why: 'unset' })
      const [taken] = yield* sql<{ deviceId: string; role: string; revokedAt: string | null }>`
        SELECT device_id, role, revoked_at FROM client_devices WHERE public_key = ${device.publicKey}`
      if (taken !== undefined) {
        if (taken.role === 'paired_device' && taken.revokedAt === null)
          return { workspaceId: workspace.id, deviceId: taken.deviceId, enrolled: false }
        return yield* new OwnerRefused({ why: 'key_taken' })
      }
      const [owned] = yield* sql<{ deviceId: string }>`
        SELECT device_id FROM client_devices WHERE role = 'paired_device' AND revoked_at IS NULL LIMIT 1`
      if (owned !== undefined) return yield* new OwnerRefused({ why: 'owned' })
      const { deviceId } = yield* addDevice(workspace.personId, { ...device, role: 'paired_device' })
      return { workspaceId: workspace.id, deviceId, enrolled: true }
    }).pipe(sql.withTransaction)
  })

export class ClientIdentities extends Context.Service<
  ClientIdentities,
  {
    lookup(deviceId: string): Effect.Effect<RegisteredClient | undefined, ApiError>
    register(input: Registration): Effect.Effect<RegisteredClient, ApiError>
    list(input?: ClientListOptions): Effect.Effect<ClientPage, ApiError>
    revoke(deviceId: string): Effect.Effect<void, ApiError>
    challenge(deviceId: string): Effect.Effect<ClientChallenge, ApiError>
    authenticate(challenge: ClientChallenge, signature: string): Effect.Effect<ClientIdentity, ApiError>
    check(identity: ClientIdentity): Effect.Effect<void, ApiError>
    readonly revoked: Stream.Stream<string>
    watchRevocation(deviceId: string): Effect.Effect<Effect.Effect<void>, never, Scope.Scope>
  }
>()('@althar/runtime/ClientIdentities') {
  static readonly layer = Layer.effect(
    ClientIdentities,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const crypto = yield* SecureRandom.SecureRandom
      const ledger = yield* Ledger
      /**
       * A device paired or revoked, said on the workspace's own log in the transaction that writes it (docs/research/
       * what-spans-projects.md): every client lists the devices as they are. A revocation is told at once besides, to
       * close its connections (`revoked`).
       */
      const deviceChanged = (deviceId: string, revision: number) =>
        ledger.notify({ aggregateType: 'client_device', aggregateId: deviceId, aggregateRevision: revision })
      const revoked = yield* PubSub.sliding<string>(MAX_CLIENTS)
      const watchers = new Map<string, Set<Deferred.Deferred<void>>>()
      const challenges = new Map<string, { readonly challenge: ClientChallenge; readonly revision: number }>()
      const findOn = (client: SqlClient.SqlClient) => (deviceId: string) =>
        client<RegisteredClient & { actorId: string }>`
      SELECT c.device_id, d.name, c.public_key, c.role, c.revision, c.created_at, c.revoked_at, c.actor_id
      FROM client_devices c JOIN devices d ON d.id = c.device_id WHERE c.device_id = ${deviceId}`
      const find = findOn(sql)
      /*
       * A device's record as each of its calls is checked by: what was committed, on the store's readers, so no call of a
       * paired device or another computer's socket waits for a write under way, nor holds the thread that answers the person.
       * Taken out, it is so once `revoke` answers, which commits first: every call checked after reads it.
       */
      const committed = findOn((yield* Database.ReadLane).client)
      const list = (input: ClientListOptions = {}) =>
        Effect.gen(function* () {
          const options = yield* Schema.decodeUnknownEffect(ClientListOptions)(input).pipe(
            Effect.mapError(() => codedError({ _tag: 'DeviceRefused', why: 'bad_request' }, { reason: 'InvalidRequest' })),
          )
          const limit = options.limit ?? 50
          const clients = yield* sql<RegisteredClient>`
      SELECT c.device_id, d.name, c.public_key, c.role, c.revision, c.created_at, c.revoked_at
      FROM client_devices c JOIN devices d ON d.id = c.device_id
      WHERE c.device_id > ${options.after ?? ''} ORDER BY c.device_id LIMIT ${limit + 1}`.pipe(Effect.mapError(storageFailed))
          const page = clients.slice(0, limit)
          return { clients: page, next: clients.length > limit ? (page.at(-1)?.deviceId ?? null) : null }
        })

      const register = (input: Registration) =>
        Effect.gen(function* () {
          const { name, publicKey } = yield* checkedDevice(input)
          return yield* Effect.gen(function* () {
            const [existing] = yield* sql<{ deviceId: string }>`SELECT device_id FROM client_devices WHERE public_key = ${publicKey}`
            if (existing !== undefined) {
              const [registered] = yield* find(existing.deviceId)
              if (registered !== undefined && registered.revokedAt === null && registered.role === input.role) {
                const { actorId: _actorId, ...client } = registered
                return client
              }
              return yield* codedError({ _tag: 'DeviceRefused', why: 'key_taken' }, { reason: 'ClientAlreadyRegistered' })
            }
            const [count] = yield* sql<{ count: number }>`SELECT count(*) AS count FROM client_devices WHERE revoked_at IS NULL`
            if ((count?.count ?? 0) >= MAX_CLIENTS)
              return yield* codedError({ _tag: 'DeviceRefused', why: 'too_many' }, { reason: 'ClientLimit' })
            return yield* addDevice(instance.personId, { name, publicKey, role: input.role }).pipe(
              Effect.provideService(SqlClient.SqlClient, sql),
              Effect.provideService(Ledger, ledger),
              Effect.provideService(SecureRandom.SecureRandom, crypto),
            )
          }).pipe(sql.withTransaction)
        }).pipe(Effect.mapError((error) => (error instanceof ApiError ? error : storageFailed())))

      const revoke = (deviceId: string) =>
        Effect.gen(function* () {
          const [client] = yield* find(deviceId)
          if (client === undefined) return yield* codedError({ _tag: 'DeviceRefused', why: 'not_found' }, { reason: 'ClientNotFound' })
          yield* Effect.gen(function* () {
            const at = yield* now
            const [taken] = yield* sql<{ revision: number }>`
              UPDATE client_devices SET revoked_at = coalesce(revoked_at, ${at}), revision = revision + 1
              WHERE device_id = ${deviceId} AND revoked_at IS NULL RETURNING revision`
            // Its approvers go with it (ADR-119): what it signed but hadn't sent is turned away. The device's change says it.
            yield* sql`UPDATE approvers SET revoked_at = ${at}, revision = revision + 1 WHERE device_id = ${deviceId} AND revoked_at IS NULL`
            if (taken !== undefined) yield* deviceChanged(deviceId, taken.revision)
          }).pipe(sql.withTransaction)
          for (const [nonce, pending] of challenges) if (pending.challenge.deviceId === deviceId) challenges.delete(nonce)
          for (const watcher of watchers.get(deviceId) ?? []) yield* Deferred.succeed(watcher, undefined)
          yield* PubSub.publish(revoked, deviceId)
        }).pipe(Effect.mapError((error) => (error instanceof ApiError ? error : storageFailed())))

      const challenge = (deviceId: string) =>
        Effect.gen(function* () {
          const at = yield* Clock.currentTimeMillis
          for (const [nonce, pending] of challenges) if (pending.challenge.expiresAt <= at) challenges.delete(nonce)
          const [client] = yield* find(deviceId)
          if (client === undefined || client.revokedAt !== null || challenges.size >= MAX_CHALLENGES) return yield* authenticationFailed()
          // Multiple windows may authenticate concurrently, with a bound per device as well as for the whole workspace.
          if ([...challenges.values()].filter((pending) => pending.challenge.deviceId === deviceId).length >= MAX_CHALLENGES_PER_DEVICE)
            return yield* authenticationFailed()
          const made: ClientChallenge = {
            protocol: 1,
            workspaceId: instance.workspaceId,
            deviceId,
            apiVersion: API_VERSION,
            nonce: randomBytes(32).toString('base64url'),
            expiresAt: at + AUTHENTICATION_WINDOW,
          }
          challenges.set(made.nonce, { challenge: made, revision: client.revision })
          return made
        }).pipe(Effect.mapError((error) => (error instanceof ApiError ? error : storageFailed())))

      const authenticate = (input: ClientChallenge, said: string) =>
        Effect.gen(function* () {
          const challenge = yield* Schema.decodeUnknownEffect(Schema.toType(ClientChallenge))(input).pipe(
            Effect.mapError(authenticationFailed),
          )
          const signature = yield* Schema.decodeUnknownEffect(ClientSignature)(said).pipe(Effect.mapError(authenticationFailed))
          const pending = challenges.get(challenge.nonce)
          challenges.delete(challenge.nonce)
          if (
            pending === undefined ||
            clientChallengeMessage(pending.challenge) !== clientChallengeMessage(challenge) ||
            challenge.expiresAt <= (yield* Clock.currentTimeMillis)
          )
            return yield* authenticationFailed()
          const [client] = yield* find(challenge.deviceId)
          if (client === undefined || client.revokedAt !== null || client.revision !== pending.revision)
            return yield* authenticationFailed()
          const verified = yield* Effect.tryPromise({
            try: async () => {
              const key = await webcrypto.subtle.importKey('raw', Buffer.from(client.publicKey, 'base64url'), 'Ed25519', false, ['verify'])
              return webcrypto.subtle.verify(
                'Ed25519',
                key,
                Buffer.from(signature, 'base64url'),
                Buffer.from(clientChallengeMessage(challenge)),
              )
            },
            catch: authenticationFailed,
          })
          if (!verified) return yield* authenticationFailed()
          return {
            workspaceId: instance.workspaceId,
            actorId: client.actorId,
            deviceId: client.deviceId,
            role: client.role,
          } satisfies ClientIdentity
        }).pipe(Effect.mapError((error) => (error instanceof ApiError ? error : storageFailed())))

      const check = (identity: ClientIdentity) =>
        Effect.gen(function* () {
          if (identity.workspaceId !== instance.workspaceId) return yield* authenticationFailed()
          if (
            identity.role === 'window' ||
            identity.role === 'internal' ||
            (identity.role === 'socket' && identity.deviceId === instance.deviceId)
          ) {
            if (identity.actorId !== instance.personId || identity.deviceId !== instance.deviceId) return yield* authenticationFailed()
            return
          }
          const [client] = yield* committed(identity.deviceId)
          if (client === undefined || client.revokedAt !== null || client.actorId !== identity.actorId || client.role !== identity.role)
            return yield* codedError({ _tag: 'DeviceRefused', why: 'revoked' }, { reason: 'ClientRevoked' })
        }).pipe(Effect.mapError((error) => (error instanceof ApiError ? error : storageFailed())))

      const watchRevocation = (deviceId: string) =>
        Effect.gen(function* () {
          const signal = yield* Deferred.make<void>()
          const listeners = watchers.get(deviceId) ?? new Set<Deferred.Deferred<void>>()
          watchers.set(deviceId, listeners)
          listeners.add(signal)
          yield* Effect.addFinalizer(() =>
            Effect.sync(() => {
              listeners.delete(signal)
              if (listeners.size === 0) watchers.delete(deviceId)
            }),
          )
          return Deferred.await(signal)
        })
      const lookup = (deviceId: string) =>
        Effect.map(find(deviceId), ([row]) => {
          if (row === undefined) return undefined
          const { actorId: _actorId, ...client } = row
          return client
        }).pipe(Effect.mapError(storageFailed))
      return ClientIdentities.of({
        lookup,
        register,
        list,
        revoke,
        challenge,
        authenticate,
        check,
        watchRevocation,
        revoked: Stream.fromPubSub(revoked),
      })
    }),
  )
}
