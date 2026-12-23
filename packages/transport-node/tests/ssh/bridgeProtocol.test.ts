import { PassThrough } from 'node:stream'

import { API_VERSION } from '@althar/contracts'
import { Effect } from 'effect'
import { describe, expect, it } from 'vitest'

import { bridgeOpened, receiveBridgeIdentity, receiveOwnerIdentity, socketReady } from '../../src/ssh/bridgeProtocol'
import { streamPort } from '../../src/stream/streamPort'

const workspaceId = `home_${'1'.repeat(32)}`
const identity = { workspaceId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' as const }
const withPorts = async (exercise: (client: ReturnType<typeof streamPort>, server: ReturnType<typeof streamPort>) => Promise<void>) => {
  const left = new PassThrough()
  const right = new PassThrough()
  const client = streamPort({ readable: left, writable: right })
  const server = streamPort({ readable: right, writable: left })
  try {
    await exercise(client, server)
  } finally {
    client.close()
    server.close()
  }
}
describe('the socket-only SSH bridge handshake', () => {
  it('pins identity and preserves an RPC frame arriving with readiness', async () =>
    withPorts(async (client, server) => {
      server.post(socketReady(identity))
      server.post([0])
      expect(await Effect.runPromise(receiveBridgeIdentity(client, workspaceId))).toEqual(identity)
      const heard: unknown[] = []
      client.listen((value) => {
        heard.push(value)
      })
      await Promise.resolve()
      expect(heard).toEqual([[0]])
    }))
  it('refuses an unexpected workspace, API, authority, rejection or malformed reply', async () => {
    for (const [reply, reason] of [
      [{ ...socketReady(identity), identity: { ...identity, workspaceId: `home_${'4'.repeat(32)}` } }, 'HomeMismatch'],
      [{ ...socketReady(identity), apiVersion: API_VERSION + 1 }, 'ApiVersionMismatch'],
      [{ ...socketReady(identity), identity: { ...identity, role: 'window' } }, 'AuthenticationFailed'],
      [{ type: 'BridgeRejected', protocol: 1, reason: 'HostUnavailable' }, 'HostUnavailable'],
      [{ type: 'not a host' }, 'AuthenticationFailed'],
    ] as const)
      await withPorts(async (client, server) => {
        server.post(reply)
        expect(await Effect.runPromise(Effect.flip(receiveBridgeIdentity(client, workspaceId)))).toMatchObject({ reason })
      })
    // A host of another major version says which it serves, and the client which to update.
    for (const [apiVersion, words] of [
      [API_VERSION + 1, 'This workspace runs a newer Althar than this one. Update this one, then connect again.'],
      [API_VERSION - 1, 'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.'],
    ] as const)
      await withPorts(async (client, server) => {
        server.post({ type: 'BridgeRejected', protocol: 1, reason: 'ApiVersionMismatch', apiVersion })
        expect(await Effect.runPromise(Effect.flip(receiveBridgeIdentity(client, workspaceId)))).toMatchObject({
          reason: 'ApiVersionMismatch',
          message: words,
        })
      })
    await withPorts(async (client) => {
      expect(await Effect.runPromise(Effect.flip(receiveBridgeIdentity(client, 'untrusted')))).toMatchObject({
        reason: 'InvalidConnection',
      })
    })
  })
})

describe("the owner's SSH bridge handshake", () => {
  const owner = { ...identity, role: 'paired_device' as const }
  const signing = { deviceId: owner.deviceId, sign: (message: string) => Effect.succeed(`signed ${message.length}`) }
  /** The workspace's half of a device's sign-in, through the bridge: its challenge, and what it says once the proof comes. */
  const workspace = (server: ReturnType<typeof streamPort>, said: unknown) => {
    server.listen((message) => {
      const type = (message as { readonly type?: string }).type
      if (type === 'Hello')
        server.post({
          protocol: 1,
          // As the wire has it: a workspace's id under the key it had before.
          homeId: workspaceId,
          deviceId: owner.deviceId,
          apiVersion: API_VERSION,
          nonce: 'A'.repeat(43),
          expiresAt: Date.now() + 30_000,
        })
      if (type === 'Proof') server.post(said)
    })
  }

  it("signs in through it with the window's own key, as the person", async () =>
    withPorts(async (client, server) => {
      server.post(bridgeOpened)
      workspace(server, { type: 'Authenticated', identity: owner, apiVersion: API_VERSION })
      expect(await Effect.runPromise(receiveOwnerIdentity(client, workspaceId, signing))).toEqual(owner)
    }))

  it('refuses a socket, another device, a rejection, or a bridge that signs in for the window', async () => {
    for (const [first, said, reason] of [
      [bridgeOpened, { type: 'Authenticated', identity, apiVersion: API_VERSION }, 'AuthenticationFailed'],
      [
        bridgeOpened,
        { type: 'Authenticated', identity: { ...owner, deviceId: `dev_${'5'.repeat(32)}` }, apiVersion: API_VERSION },
        'AuthenticationFailed',
      ],
      [{ type: 'BridgeRejected', protocol: 1, reason: 'HostUnavailable' }, undefined, 'HostUnavailable'],
      // A host that answers as a socket's bridge does, with an identity of its own making: never taken for the owner.
      [socketReady(owner), undefined, 'AuthenticationFailed'],
    ] as const)
      await withPorts(async (client, server) => {
        server.post(first)
        if (said !== undefined) workspace(server, said)
        expect(await Effect.runPromise(Effect.flip(receiveOwnerIdentity(client, workspaceId, signing)))).toMatchObject({ reason })
      })
  })
})
