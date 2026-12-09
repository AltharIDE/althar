// @vitest-environment node
import {
  API_VERSION,
  apiLayer,
  Api,
  type ApiHandlers,
  ClientAuthority,
  type ClientIdentity,
  type ConnectionInfo,
  type DomMessagePort,
  emitterPort,
  serverProtocol,
  socketCallsOf,
} from '@althar/contracts'
import { Effect, Exit, Fiber, Layer, Scope, Stream } from 'effect'
import { RpcServer } from 'effect/rpc'
import { afterEach, expect, it, vi } from 'vitest'

import { waitFor } from '@althar/testing'
import { home as homeSnapshot } from '../../fixtures'
import { canCall, connect, homeLacksCall } from '../../../src/renderer/data/client'

const identity: ClientIdentity = {
  homeId: `home_${'1'.repeat(32)}`,
  actorId: `act_${'2'.repeat(32)}`,
  deviceId: `dev_${'3'.repeat(32)}`,
  role: 'socket',
}
const info: ConnectionInfo = {
  identity,
  hostDeviceId: identity.deviceId,
  apiVersion: API_VERSION,
  appVersion: 'fixture',
  positions: { homeId: identity.homeId, logs: [{ log: identity.homeId, sequence: 0, checkpoint: null }] },
}
/** Another home's places, in its own log. */
const elsewhere = `home_${'4'.repeat(32)}`
const otherPlaces = { homeId: elsewhere, logs: [{ log: elsewhere, sequence: 0, checkpoint: null }] }
const scopes: Scope.Closeable[] = []
afterEach(async () => {
  for (const scope of scopes.splice(0)) await Effect.runPromise(Scope.close(scope, Exit.void))
})
const server = async (reply: ConnectionInfo) => {
  const channel = new MessageChannel()
  const called = vi.fn()
  const handlers = new Proxy(
    {},
    {
      get: (_target, tag: string) => () => {
        called(tag)
        return tag === 'CreateTask'
          ? Effect.die('Fixture connection failed')
          : tag === 'WatchFrom'
            ? Stream.never
            : Effect.succeed(tag === 'GetHome' ? homeSnapshot() : reply)
      },
    },
  )
  const layer = RpcServer.layer(Api).pipe(
    Layer.provide(Layer.succeed(ClientAuthority, (effect) => effect)),
    Layer.provide(apiLayer(handlers as ApiHandlers)),
    Layer.provide(serverProtocol(emitterPort(channel.port1 as never, (data) => data))),
  ) as Layer.Layer<never>
  const scope = await Effect.runPromise(Scope.make())
  scopes.push(scope)
  await Effect.runPromise(Effect.forkIn(Layer.launch(layer), scope))
  return { port: channel.port2 as unknown as DomMessagePort, called }
}
it('checks remote identity before exposing the client and refuses person-only methods before sending them', async () => {
  const at = await server(info)
  const client = await connect(at.port, identity)
  try {
    expect(client.connection).toEqual(info)
    await expect(client.answer({ attentionId: 'permission', decision: 'allow' })).rejects.toMatchObject({
      reason: 'HomeKeeps',
      detail: 'Answer',
    })
    expect(at.called.mock.calls).toEqual([['GetConnectionInfo']])
    // Its store's watch from another home's places is refused before it goes.
    const refused = await Effect.runPromise(Effect.flip(Stream.runDrain(client.home.watchFrom(otherPlaces, { kinds: [] }))))
    expect(refused).toMatchObject({ message: expect.stringContaining('another home') })
    expect(at.called.mock.calls).toEqual([['GetConnectionInfo']])
  } finally {
    await client.close()
  }
})
it('fails closed for a changed home, actor, device, authority, API or checked position', async () => {
  for (const reply of [
    { ...info, identity: { ...identity, homeId: `home_${'4'.repeat(32)}` } },
    { ...info, identity: { ...identity, actorId: `act_${'4'.repeat(32)}` } },
    { ...info, identity: { ...identity, deviceId: `dev_${'4'.repeat(32)}` } },
    { ...info, identity: { ...identity, role: 'window' as const } },
    { ...info, apiVersion: API_VERSION + 1 },
    { ...info, positions: otherPlaces },
    // A place no log can have: a change's, with no checkpoint.
    { ...info, positions: { ...info.positions, logs: [{ log: identity.homeId, sequence: 1, checkpoint: null }] } },
  ]) {
    const at = await server(reply)
    await expect(connect(at.port, identity)).rejects.toBeDefined()
    expect(at.called.mock.calls).toEqual([['GetConnectionInfo']])
  }
})

it('on a home of an older release, refuses a call it doesn’t have before it goes, and makes the ones it has', async () => {
  const has = [...Api.requests.keys()].filter((tag) => tag !== 'GetMachine' && tag !== 'GetStorageSize')
  const at = await server({ ...info, calls: ['GetHome', 'GetMachine'], has })
  const client = await connect(at.port, identity)
  try {
    expect(canCall(client, 'GetMachine')).toBe(false)
    expect(homeLacksCall(client, 'GetMachine')).toBe(true)
    await expect(client.getMachine()).rejects.toMatchObject({
      reason: 'HomeLacks',
      detail: 'GetMachine',
      message: 'This home runs an older Althar, without this yet. Update Althar on the home to use it.',
    })
    expect(await client.getHome()).toEqual(homeSnapshot())
    expect(at.called.mock.calls).toEqual([['GetConnectionInfo'], ['GetHome']])
    // So is one it has, of a release from before a window on another computer could make it, that it doesn't list for it.
    expect(homeLacksCall(client, 'GetPlaces')).toBe(true)
    await expect(client.getPlaces()).rejects.toMatchObject({ reason: 'HomeLacks', detail: 'GetPlaces' })
    // One it has that no window on another computer may make is refused as before, as the home's to keep.
    expect(homeLacksCall(client, 'ListEditors')).toBe(false)
    await expect(client.listEditors()).rejects.toMatchObject({ reason: 'HomeKeeps' })
    // And so is one it lacks that no such window may make: updating the home wouldn't give it.
    expect(homeLacksCall(client, 'GetStorageSize')).toBe(false)
    await expect(client.getStorageSize('logs', false)).rejects.toMatchObject({ reason: 'HomeKeeps' })
  } finally {
    await client.close()
  }
})

it('makes the store’s reads and watches on any home of its API version, never refusing them before they go', async () => {
  // As a home of this release answers a window on another computer, saying what it has and what this one may call.
  const at = await server({ ...info, calls: socketCallsOf(false), has: [...Api.requests.keys()] })
  const client = await connect(at.port, identity)
  try {
    for (const tag of ['GetCollections', 'WatchFrom', 'WatchLive']) {
      expect(canCall(client, tag)).toBe(true)
      expect(homeLacksCall(client, tag)).toBe(false)
    }
  } finally {
    await client.close()
  }
})

it('refuses for good, in the home’s words, what only the person’s own clients make, on a home that keeps it from this window', async () => {
  // As a home answers a window paired over the network, which isn't one of them: pairing a phone isn't among its calls.
  const at = await server({ ...info, calls: socketCallsOf(false), has: [...Api.requests.keys()] })
  const client = await connect(at.port, identity)
  try {
    expect(canCall(client, 'GetPhoneAccess')).toBe(false)
    expect(homeLacksCall(client, 'GetPhoneAccess')).toBe(false)
    for (const refused of [client.getPhoneAccess(), client.createPairingCode(), client.listClientDevices({ limit: 100 })])
      await expect(refused).rejects.toMatchObject({
        reason: 'Forbidden',
        message: 'Pair and remove devices from a window over SSH, or on the home itself.',
        code: { _tag: 'Forbidden', why: 'admin' },
      })
    // One the home will take from a window like it, once it does, is still the home's to keep for now.
    await expect(client.answer({ attentionId: 'permission', decision: 'allow' })).rejects.toMatchObject({ reason: 'HomeKeeps' })
    expect(at.called.mock.calls).toEqual([['GetConnectionInfo']])
  } finally {
    await client.close()
  }
})

it('says which to update where its home speaks another major version', async () => {
  for (const [apiVersion, words] of [
    [API_VERSION + 1, 'This home runs a newer Althar than this one. Update this one, then connect again.'],
    [API_VERSION - 1, 'This home runs an older Althar than this one. Update Althar on the home, then connect again.'],
  ] as const) {
    const at = await server({ ...info, apiVersion })
    await expect(connect(at.port, identity)).rejects.toMatchObject({
      reason: 'ApiVersionMismatch',
      message: words,
      clientVersion: API_VERSION,
      runtimeVersion: apiVersion,
    })
  }
})

it('forwards permission confirmation only through the desktop bridge when it is available', async () => {
  const at = await server(info)
  const confirm = vi.fn(async () => {})
  const client = await connect(at.port, identity, confirm)
  try {
    await client.answer({ attentionId: 'permission', decision: 'allow', always: 'exact' })
    expect(confirm).toHaveBeenCalledExactlyOnceWith({
      commandId: expect.stringMatching(/^cmd_[0-9a-f]{32}$/),
      attentionId: 'permission',
      decision: 'allow',
      always: 'exact',
    })
    expect(at.called.mock.calls).toEqual([['GetConnectionInfo']])
  } finally {
    await client.close()
  }
})

it('loads the home while its checked change feed remains open', async () => {
  const at = await server(info)
  const client = await connect(at.port, identity)
  const watch = Effect.runFork(Stream.runDrain(client.home.watchFrom(info.positions ?? otherPlaces, { kinds: [] })))
  const stop = () => void Effect.runFork(Fiber.interrupt(watch))
  try {
    await waitFor(
      async () => at.called.mock.calls,
      (calls) => calls.some(([tag]) => tag === 'WatchFrom'),
    )
    expect(await client.getHome()).toEqual(homeSnapshot())
    expect(at.called.mock.calls).toContainEqual(['WatchFrom'])
    expect(at.called.mock.calls).toContainEqual(['GetHome'])
  } finally {
    stop()
    await client.close()
  }
})

it('does not replay a remote command when its response fails unexpectedly', async () => {
  const at = await server(info)
  const client = await connect(at.port, identity)
  try {
    await expect(client.createTask({ projectId: 'fixture', title: 'Once' })).rejects.toBeDefined()
    expect(at.called.mock.calls.filter(([tag]) => tag === 'CreateTask')).toHaveLength(1)
  } finally {
    await client.close()
  }
})
