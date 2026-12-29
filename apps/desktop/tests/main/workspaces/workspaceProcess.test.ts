// @vitest-environment node
import { EventEmitter } from 'node:events'
import { API_VERSION } from '@althar/contracts'
import { Effect, Fiber } from 'effect'
import { TestClock } from 'effect/testing'
import { it as effectIt } from '@effect/vitest'
import { afterEach, expect, it, vi } from 'vitest'

import {
  connectWorkspaceProcess,
  dialed,
  inspectWorkspaceProcess,
  relayedDials,
  type WorkspaceProcess,
} from '../../../src/main/workspaces/process'

const workspace = { id: `remote_${'1'.repeat(32)}`, name: 'Fixture', workspaceId: `home_${'2'.repeat(32)}`, ssh: { target: 'fixture' } }
const status = { workspaceId: workspace.workspaceId, hostDeviceId: `dev_${'3'.repeat(32)}`, version: 'fixture', apiVersion: API_VERSION }
const fixture = () => {
  const events = new EventEmitter()
  const child = {
    on: (event: 'message' | 'exit', listener: (...args: ReadonlyArray<unknown>) => void) => events.on(event, listener),
    postMessage: vi.fn(),
    kill: vi.fn(() => true),
  } satisfies WorkspaceProcess
  return { child, events, fork: () => child }
}
afterEach(() => vi.useRealTimers())

it('transfers one port, ignores duplicate ready messages, and reports a disconnect only once', async () => {
  const at = fixture()
  const connected = vi.fn()
  const disconnected = vi.fn()
  const port = {}
  const process = connectWorkspaceProcess(at.fork, workspace, port, { connected, disconnected })
  expect(at.child.postMessage).toHaveBeenCalledWith({ type: 'connect', workspace }, [port])
  at.events.emit('message', { type: 'connected', identity: 'fixture' })
  at.events.emit('message', { type: 'connected', identity: 'duplicate' })
  expect(connected).toHaveBeenCalledExactlyOnceWith('fixture')
  at.events.emit('message', { type: 'disconnected', problem: 'Closed' })
  at.events.emit('exit')
  at.events.emit('message', { type: 'connected', identity: 'late' })
  expect(disconnected).toHaveBeenCalledExactlyOnceWith('Closed')
  await Effect.runPromise(process.stop)
  expect(at.child.kill).not.toHaveBeenCalled()
})
it('closes a tunnel with an invalid identity and bounds its public error', () => {
  const at = fixture()
  const disconnected = vi.fn()
  connectWorkspaceProcess(
    at.fork,
    workspace,
    {},
    {
      connected: () => {
        throw new Error('private details')
      },
      disconnected,
    },
  )
  at.events.emit('message', { type: 'connected', identity: {} })
  expect(disconnected).toHaveBeenCalledExactlyOnceWith('The workspace returned an unexpected identity or authority.')
  expect(at.child.postMessage).toHaveBeenCalledWith({ type: 'disconnect' })
  at.events.emit('exit')
  expect(disconnected).toHaveBeenCalledTimes(1)
})
it('cancels discovery, discards a late result and kills a helper that ignores the close', async () => {
  vi.useFakeTimers()
  const at = fixture()
  const abort = new AbortController()
  const checking = inspectWorkspaceProcess(at.fork, workspace.ssh, abort.signal)
  const rejected = expect(checking).rejects.toThrow('cancelled')
  abort.abort()
  at.events.emit('message', { type: 'inspected', status })
  await rejected
  expect(at.child.postMessage).toHaveBeenCalledWith({ type: 'disconnect' })
  await vi.advanceTimersByTimeAsync(12_000)
  expect(at.child.kill).toHaveBeenCalledOnce()
  at.events.emit('exit')
  expect(vi.getTimerCount()).toBe(0)
})
it('bounds an unanswered inspection and removes all timers when the helper exits', async () => {
  vi.useFakeTimers()
  const at = fixture()
  const checking = inspectWorkspaceProcess(at.fork, workspace.ssh, new AbortController().signal)
  const rejected = expect(checking).rejects.toThrow('did not answer')
  await vi.advanceTimersByTimeAsync(45_000)
  await rejected
  at.events.emit('exit')
  await vi.advanceTimersByTimeAsync(12_000)
  expect(at.child.kill).not.toHaveBeenCalled()
  expect(vi.getTimerCount()).toBe(0)
})
it('does not fork an already cancelled check and cleans up a helper that cannot receive messages', async () => {
  vi.useFakeTimers()
  const at = fixture()
  const fork = vi.fn(at.fork)
  await expect(inspectWorkspaceProcess(fork, workspace.ssh, AbortSignal.abort())).rejects.toThrow('cancelled')
  expect(fork).not.toHaveBeenCalled()
  at.child.postMessage.mockImplementation(() => {
    throw new Error('IPC closed')
  })
  await expect(inspectWorkspaceProcess(at.fork, workspace.ssh, new AbortController().signal)).rejects.toThrow('could not start')
  at.events.emit('exit')
  expect(vi.getTimerCount()).toBe(0)
})

effectIt.effect('bounds tunnel shutdown and ignores late readiness once stopping', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const at = fixture()
      const connected = vi.fn()
      const disconnected = vi.fn()
      const process = connectWorkspaceProcess(at.fork, workspace, {}, { connected, disconnected })
      const stopping = yield* Effect.forkScoped(process.stop)
      yield* TestClock.adjust('12 seconds')
      yield* Fiber.join(stopping)
      expect(at.child.kill).toHaveBeenCalledOnce()
      at.events.emit('message', { type: 'connected', identity: 'late' })
      at.events.emit('exit')
      expect(connected).not.toHaveBeenCalled()
      expect(disconnected).not.toHaveBeenCalled()
    }),
  ),
)

it('dials a workspace through Althar’s relay only while accounts are on, keeping its relay names either way', () => {
  const own = {
    origin: 'https://my-vps.test:6769',
    workspaceId: workspace.workspaceId,
    deviceId: `dev_${'4'.repeat(32)}`,
    tlsKeyPin: 'pin',
  }
  const https = { ...own, relays: ['h-1.eu.relay.althar.ai'] }
  const relayed = { id: workspace.id, name: workspace.name, workspaceId: workspace.workspaceId, https }
  // Off, as a release has it: its own address alone, as before the relay.
  expect(dialed(relayed, false).https).toEqual(own)
  expect(relayed.https.relays).toEqual(['h-1.eu.relay.althar.ai'])
  // On, its names go with it; a workspace with none, or over SSH, is as it is.
  expect(dialed(relayed, true)).toBe(relayed)
  expect(dialed(workspace, false)).toBe(workspace)
})

it('names the windows whose workspace was dialed through the relay too, once, for dialing them again as accounts go off', () => {
  const own = {
    origin: 'https://my-vps.test:6769',
    workspaceId: workspace.workspaceId,
    deviceId: `dev_${'4'.repeat(32)}`,
    tlsKeyPin: 'pin',
  }
  const relayed = {
    id: workspace.id,
    name: workspace.name,
    workspaceId: workspace.workspaceId,
    https: { ...own, relays: ['h-1.eu.relay.althar.ai'] },
  }
  const direct = { id: workspace.id, name: workspace.name, workspaceId: workspace.workspaceId, https: own }
  const dials = relayedDials()
  dials.dialed(1, relayed)
  dials.dialed(2, direct)
  dials.dialed(3, workspace)
  dials.dialed(4, relayed)
  // Window 4 is dialed again, now at its own address alone: it's no longer one of them.
  dials.dialed(4, dialed(relayed, false))
  expect(dials.take()).toEqual([1])
  expect(dials.take()).toEqual([])
})
