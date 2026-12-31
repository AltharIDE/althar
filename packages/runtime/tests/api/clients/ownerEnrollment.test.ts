import { generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Api, clientProtocol, PAIRED_CALLS, type PortLike } from '@althar/contracts'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { authenticateApiClient, openApiSocket } from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Layer, Scope } from 'effect'
import { RpcClient } from 'effect/rpc'

import { services } from '../../../src/api/api'
import { listenLocalApi } from '../../../src/api/clients/apiSocket'
import { ClientIdentities, enrollOwner } from '../../../src/api/clients/identities'
import { enrollOwner as enrollStopped } from '../../../src/host'
import { Secrets } from '../../../src/connections/secrets'
import { RuntimeConfig, WebCrypto } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { fakeAgents, fakeConnectors, ROOMY } from '../../support/support'

/*
 * The person's window enrolled as a workspace's owner, as its host does while the workspace's service is stopped
 * (docs/decisions/foundations.md, "A paired window is the person on its workspace"): once, by one key, and never while
 * anything else has the store open.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`
const environment = services({
  database: ':memory:',
  worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-owner-work-')),
  appVersion: 'test',
  deviceName: 'Host',
  agents: fakeAgents(),
  secrets: Secrets.memory(),
  connectors: fakeConnectors({}),
  busy: { machine: ROOMY },
})

const keys = () => {
  const pair = generateKeyPairSync('ed25519')
  const publicKey = pair.publicKey.export({ format: 'jwk' }).x
  if (publicKey === undefined) throw new Error('Ed25519 public key has no x coordinate')
  return {
    publicKey,
    sign: (message: string) => Effect.sync(() => sign(null, Buffer.from(message), pair.privateKey).toString('base64url')),
  }
}

const client = (port: PortLike) =>
  Effect.gen(function* () {
    const protocol = yield* Layer.build(clientProtocol(port))
    return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  })

const why = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
  Effect.map(
    Effect.flip(effect),
    (error) => (error as { readonly why?: string; readonly _tag?: string }).why ?? (error as { readonly _tag?: string })._tag,
  )

describe("a workspace's owner", () => {
  it.effect('is the first key enrolled: the same key again is the same device, and any other is refused', () =>
    Effect.gen(function* () {
      const identities = yield* ClientIdentities
      const window = keys()
      const first = yield* enrollOwner({ name: 'Studio Mac', publicKey: window.publicKey })
      assert.isTrue(first.enrolled)
      assert.deepStrictEqual(yield* enrollOwner({ name: 'Studio Mac', publicKey: window.publicKey }), { ...first, enrolled: false })
      assert.strictEqual(first.workspaceId, (yield* Instance).workspaceId)
      assert.strictEqual((yield* identities.lookup(first.deviceId))?.role, 'paired_device')
      // Another window, or anything else asking with a key of its own, is refused while the workspace has an owner.
      assert.strictEqual(yield* why(enrollOwner({ name: 'Laptop', publicKey: keys().publicKey })), 'owned')
      // A key a socket was paired with is that socket's: it is never made the person.
      const phone = keys()
      yield* identities.register({ name: 'Phone', publicKey: phone.publicKey, role: 'socket' })
      assert.strictEqual(yield* why(enrollOwner({ name: 'Phone', publicKey: phone.publicKey })), 'key_taken')
      assert.strictEqual(yield* why(enrollOwner({ name: 'Bad', publicKey: 'bad' })), 'bad_key')
      assert.strictEqual(yield* why(enrollOwner({ name: '  ', publicKey: keys().publicKey })), 'bad_key')
      // Revoked, its key stays revoked; the workspace may take a new owner.
      yield* identities.revoke(first.deviceId)
      assert.strictEqual(yield* why(enrollOwner({ name: 'Studio Mac', publicKey: window.publicKey })), 'key_taken')
      assert.isTrue((yield* enrollOwner({ name: 'Laptop', publicKey: keys().publicKey })).enrolled)
    }).pipe(Effect.provide(environment)),
  )

  it.live("signs in on the workspace's socket as the person, who makes all but its computer's own; no other key does", () =>
    Effect.gen(function* () {
      const window = keys()
      const { deviceId } = yield* enrollOwner({ name: 'Studio Mac', publicKey: window.publicKey })
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-owner-profile-')))
      const port = yield* openApiSocket(endpoint.address)
      const identity = yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'device', deviceId, sign: window.sign })
      assert.strictEqual(identity.role, 'paired_device')
      assert.strictEqual(identity.deviceId, deviceId)
      const api = yield* client(port)
      const info = yield* api.GetConnectionInfo({})
      assert.deepStrictEqual(info.calls, PAIRED_CALLS.toSorted())
      // The person's word is taken: a task's agents let do everything, as from their window here.
      const projects = yield* api.ListProjects()
      assert.isArray(projects.projects)
      const refused = (effect: Effect.Effect<unknown, unknown>) =>
        Effect.map(Effect.flip(effect), (error) => (error as { readonly reason?: string }).reason)
      assert.notStrictEqual(
        yield* refused(api.SetTaskAllowEverything({ commandId: commandId(), taskId: 'task_gone', allowEverything: true })),
        'PersonRequired',
      )
      // What is this computer's own stays with a window on it.
      assert.strictEqual(yield* refused(api.ListEditors({})), 'WorkspaceKeeps')
      assert.strictEqual(yield* refused(api.GetCloudAccount({})), 'WorkspaceKeeps')
      // A key that isn't the owner's signs in as nobody, by the owner's device or one never enrolled.
      for (const [device, signer] of [
        [deviceId, keys()],
        [`dev_${'7'.repeat(32)}`, window],
      ] as const) {
        const other = yield* openApiSocket(endpoint.address)
        const exit = yield* Effect.exit(
          authenticateApiClient(other, endpoint.workspaceId, { kind: 'device', deviceId: device, sign: signer.sign }),
        )
        assert.isTrue(Exit.isFailure(exit))
      }
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.effect('is enrolled only while nothing else has the store open, as the service has it while it runs', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-owner-store-'))
      const store = { filename: join(profile, 'althar.sqlite'), backups: join(profile, 'backups') }
      const window = keys()
      // A store with no workspace yet has nobody to be the owner of.
      assert.strictEqual(yield* why(enrollStopped(store, { name: 'Studio Mac', publicKey: window.publicKey })), 'unset')
      const running = yield* Scope.make()
      const workspace = Instance.layer.pipe(
        Layer.provideMerge(Ledger.layer),
        Layer.provideMerge(Database.layer(store)),
        Layer.provideMerge(WebCrypto),
        Layer.provideMerge(Layer.succeed(RuntimeConfig, { worktreeRoot: tmpdir(), appVersion: 'test', deviceName: 'Host' })),
      )
      yield* Layer.buildWithScope(workspace, running)
      assert.strictEqual(yield* why(enrollStopped(store, { name: 'Studio Mac', publicKey: window.publicKey })), 'DatabaseInUse')
      yield* Scope.close(running, Exit.void)
      const enrolled = yield* enrollStopped(store, { name: 'Studio Mac', publicKey: window.publicKey })
      assert.isTrue(enrolled.enrolled)
      assert.strictEqual(yield* why(enrollStopped(store, { name: 'Laptop', publicKey: keys().publicKey })), 'owned')
    }),
  )
})
