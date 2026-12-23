import { generateKeyPairSync, sign } from 'node:crypto'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { API_VERSION } from '@althar/contracts'
import { Agents } from '@althar/runtime'
import { apiClient, receiveBridgeIdentity, receiveOwnerIdentity, streamPort } from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Exit, Fiber, Layer, Scope } from 'effect'

import { runCommand, type HostIO } from '../../src/commands/commands'
import { HostError } from '../../src/config/errors'
import { parseOptions } from '../../src/config/options'
import { initializeWorkspace, serveWorkspace, type WorkspaceReady } from '../../src/workspace/workspace'
import type { UpdateServices } from '../../src/updates/execute'
import { temporary } from '../support'

/*
 * A window made a workspace's owner over SSH (`claim-owner`), and signing in as it through the stdio bridge
 * (`connect-stdio --device-id`): enrolled only with the workspace's service stopped, once, and the person's word taken
 * from it alone.
 */

const keys = () => {
  const pair = generateKeyPairSync('ed25519')
  const publicKey = pair.publicKey.export({ format: 'jwk' }).x
  if (publicKey === undefined) throw new Error('Ed25519 public key has no x coordinate')
  return {
    publicKey,
    sign: (message: string) => Effect.sync(() => sign(null, Buffer.from(message), pair.privateKey).toString('base64url')),
  }
}

const dependencies = (root: string) => ({
  agents: Layer.succeed(Agents, Agents.from([])),
  agentConfigs: { homeDir: root, folder: join(root, 'agent-sync') },
})

/** A workspace set up and not running, as setup leaves one before its service starts. */
const setUp = Effect.gen(function* () {
  const root = temporary()
  const options = parseOptions(['init', '--profile', join(root, 'profile'), '--key-file', join(root, 'keys/master')], {}, root)
  const initialized = yield* initializeWorkspace(options, dependencies(root))
  return { root, options, workspaceId: initialized.workspaceId }
})

/** The workspace served until `scope` closes, as its service runs it. */
const serve = (at: Effect.Success<typeof setUp>, scope: Scope.Scope) =>
  Effect.gen(function* () {
    const ready = yield* Deferred.make<WorkspaceReady>()
    yield* Effect.forkIn(
      serveWorkspace(at.options, (info) => Effect.asVoid(Deferred.succeed(ready, info)), dependencies(at.root)),
      scope,
    )
    yield* Deferred.await(ready)
  })

/** What the service manager is asked, kept: whether the service runs as it starts, and each stop and start. */
const manager = (active: boolean, stop: () => Promise<void> = async () => {}) => {
  const asked: Array<string> = []
  const services: UpdateServices = {
    active: async () => active,
    stop: async (name) => {
      asked.push(`stop ${name}`)
      await stop()
    },
    start: async (name) => {
      asked.push(`start ${name}`)
    },
    kick: async () => {},
  }
  return { asked, services }
}

const io = (services: UpdateServices, said: Array<string>, stdio?: HostIO['stdio']): HostIO => ({
  out: (text) => void said.push(text),
  node: process.execPath,
  entry: '/unused',
  path: '/usr/bin:/bin',
  updates: { services },
  ...(stdio === undefined ? {} : { stdio }),
})

const claim = (profile: string, owner: { readonly publicKey: string }, services: UpdateServices, name = 'Studio Mac') =>
  Effect.gen(function* () {
    const said: Array<string> = []
    const options = parseOptions(
      ['claim-owner', '--profile', profile, '--owner-key', owner.publicKey, '--owner-name', name, '--json'],
      {},
      profile,
    )
    yield* runCommand(options, io(services, said))
    return JSON.parse(said.join('')) as { readonly homeId: string; readonly deviceId: string; readonly enrolled: boolean }
  })

const bridge = (profile: string, workspaceId: string, device?: string) =>
  Effect.gen(function* () {
    const input = new PassThrough()
    const output = new PassThrough()
    const port = streamPort({ readable: output, writable: input })
    yield* Effect.addFinalizer(() => Effect.sync(() => port.close()))
    const options = parseOptions(
      [
        'connect-stdio',
        '--profile',
        profile,
        '--home-id',
        workspaceId,
        '--client-api-version',
        String(API_VERSION),
        ...(device === undefined ? [] : ['--device-id', device]),
      ],
      {},
      profile,
    )
    const serving = yield* Effect.forkScoped(Effect.exit(runCommand(options, io(manager(false).services, [], { input, output }))))
    return { port, serving }
  })

describe("a workspace's owner, over SSH", () => {
  it.live('is enrolled with the service stopped and started again, and signs in through the bridge as the person', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const at = yield* setUp
        const window = keys()
        const { asked, services } = manager(true)
        const claimed = yield* claim(at.options.profile, window, services)
        assert.isTrue(claimed.enrolled)
        assert.strictEqual(claimed.homeId, at.workspaceId)
        assert.deepStrictEqual(asked, ['stop althar-host', 'start althar-host'])
        const running = yield* Scope.make()
        yield* serve(at, running)
        // The same window again, while it runs: the owner already, and nothing stopped for it.
        const again = manager(true)
        assert.deepStrictEqual(yield* claim(at.options.profile, window, again.services), { ...claimed, enrolled: false })
        assert.deepStrictEqual(again.asked, [])
        const peer = yield* bridge(at.options.profile, at.workspaceId, claimed.deviceId)
        const identity = yield* receiveOwnerIdentity(peer.port, at.workspaceId, { deviceId: claimed.deviceId, sign: window.sign })
        assert.strictEqual(identity.role, 'paired_device')
        const { api, info } = yield* apiClient({ port: peer.port, identity })
        assert.notInclude(info.calls ?? [], 'ListEditors')
        assert.include(info.calls ?? [], 'Answer')
        // The person's word is taken: what it answers is the attention it names, which isn't there; never who asked.
        const answered = yield* Effect.flip(api.Answer({ commandId: `cmd_${'1'.repeat(32)}`, attentionId: 'gone', decision: 'allow' }))
        assert.notStrictEqual(answered.reason, 'PersonRequired')
        // This computer's own isn't the window's, on its own computer.
        assert.strictEqual((yield* Effect.flip(api.ListEditors({}))).reason, 'WorkspaceKeeps')
        peer.port.close()
        assert.isTrue(Exit.isSuccess(yield* Fiber.join(peer.serving)))
        yield* Scope.close(running, Exit.void)
      }),
    ),
  )

  it.live('refuses another window while the workspace has an owner, with nothing stopped, and a key never enrolled', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const at = yield* setUp
        const window = keys()
        const claimed = yield* claim(at.options.profile, window, manager(false).services)
        yield* serve(at, yield* Effect.scope)
        const other = manager(true)
        const refused = yield* Effect.flip(claim(at.options.profile, keys(), other.services, 'Laptop'))
        assert.include(refused.message, 'has an owner already')
        assert.deepStrictEqual(other.asked, [])
        // Another key, by the owner's device: the workspace's challenge isn't answered.
        const peer = yield* bridge(at.options.profile, at.workspaceId, claimed.deviceId)
        const error = yield* Effect.flip(receiveOwnerIdentity(peer.port, at.workspaceId, { deviceId: claimed.deviceId, sign: keys().sign }))
        assert.strictEqual(error.reason, 'AuthenticationFailed')
        // The bridge without a device is the SSH account's socket, as ever: never the person's.
        const socket = yield* bridge(at.options.profile, at.workspaceId)
        assert.strictEqual((yield* receiveBridgeIdentity(socket.port, at.workspaceId)).role, 'socket')
      }),
    ),
  )

  it.live('is refused while anything else has the store open, and the service is started again', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const at = yield* setUp
        yield* serve(at, yield* Effect.scope)
        // A service manager that says it stopped the service, which runs on: the store's own lock refuses the enrollment.
        const { asked, services } = manager(true)
        const refused = yield* Effect.flip(claim(at.options.profile, keys(), services))
        assert.instanceOf(refused, HostError)
        assert.strictEqual(refused instanceof HostError ? refused.code : undefined, 'ServiceUnavailable')
        assert.deepStrictEqual(asked, ['stop althar-host', 'start althar-host'])
      }),
    ),
  )

  it('takes a key and a name only for claim-owner, and a device only for connect-stdio', () => {
    const key = keys().publicKey
    const home = `home_${'1'.repeat(32)}`
    assert.deepStrictEqual(parseOptions(['claim-owner', '--owner-key', key, '--owner-name', ' Studio Mac '], {}, '/tmp').owner, {
      publicKey: key,
      name: 'Studio Mac',
    })
    for (const args of [
      ['claim-owner'],
      ['claim-owner', '--owner-key', key],
      ['claim-owner', '--owner-key', 'short', '--owner-name', 'Mac'],
      ['claim-owner', '--owner-key', key, '--owner-name', ' '],
      ['claim-owner', '--owner-key', key, '--owner-name', 'M'.repeat(121)],
      ['status', '--owner-key', key],
      ['connect-stdio', '--home-id', home, '--client-api-version', '2', '--device-id', 'dev_short'],
      ['status', '--device-id', `dev_${'2'.repeat(32)}`],
    ])
      assert.throws(() => parseOptions(args, {}, '/tmp'), undefined, undefined, args.join(' '))
    const bridged = parseOptions(
      ['connect-stdio', '--home-id', home, '--client-api-version', '2', '--device-id', `dev_${'2'.repeat(32)}`],
      {},
      '/tmp',
    )
    assert.strictEqual(bridged.bridgeDevice, `dev_${'2'.repeat(32)}`)
    assert.isUndefined(bridged.revokeDeviceId)
  })
})
