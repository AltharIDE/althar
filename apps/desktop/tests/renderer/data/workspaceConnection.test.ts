import { afterEach, expect, it, vi } from 'vitest'

import type { WorkspaceState } from '../../../src/workspaces/workspaces'
import { receiveWorkspaceConnection } from '../../../src/renderer/data/workspaceConnection'
import { fakeHost } from '../../fixtures'

const local: WorkspaceState = { current: { kind: 'local' }, connection: 'local' }
const remote: WorkspaceState = {
  current: { kind: 'ssh', workspace: { id: 'remote', workspaceId: 'workspace', name: 'Server', ssh: { target: 'box' } } },
  connection: 'connecting',
}
afterEach(() => vi.useRealTimers())
const fixture = (state: WorkspaceState = local) => {
  const target = new EventTarget()
  let listener: ((state: WorkspaceState) => void) | undefined
  const off = vi.fn()
  const host = {
    ...fakeHost(),
    workspaces: {
      state: vi.fn(async () => state),
      onState: (next: (state: WorkspaceState) => void) => {
        listener = next
        return off
      },
    },
  }
  // Only state and its subscription are used during startup.
  const open = () => receiveWorkspaceConnection(host as unknown as ReturnType<typeof fakeHost>, target as unknown as Window)
  const port = { postMessage: vi.fn() }
  const deliver = () => target.dispatchEvent(new MessageEvent('message', { data: 'althar:port', ports: [port as unknown as MessagePort] }))
  return { host, open, deliver, port, off, emit: (state: WorkspaceState) => listener?.(state) }
}

it('opens local connections on older hosts without workspaces metadata', async () => {
  const target = new EventTarget()
  const port = { postMessage: vi.fn() }
  const oldHost = fakeHost()
  const next = receiveWorkspaceConnection(oldHost, target as unknown as Window)
  target.dispatchEvent(new MessageEvent('message', { data: 'althar:port', ports: [port as unknown as MessagePort] }))
  expect(await next).toEqual({ port, workspace: local })
})

it.each([undefined, 'SSH lost'])('rejects disconnected metadata and closes a port already received (%s)', async (problem) => {
  const at = fixture({ ...remote, connection: 'disconnected', ...(problem === undefined ? {} : { problem }) })
  const opening = at.open()
  at.deliver()
  await expect(opening).rejects.toThrow(problem ?? 'The workspace disconnected.')
  expect(at.port.postMessage).toHaveBeenCalledWith([1])
  expect(at.off).toHaveBeenCalledOnce()
})

it.each(['connecting', 'connected'] as const)('refuses an unverified %s remote connection', async (connection) => {
  const at = fixture({ ...remote, connection })
  const opening = at.open()
  at.deliver()
  await expect(opening).rejects.toThrow('verified connection')
  expect(at.port.postMessage).toHaveBeenCalledWith([1])
  expect(at.off).toHaveBeenCalledOnce()
})

it.each([local, remote])('bounds startup when no port arrives ($connection)', async (state) => {
  vi.useFakeTimers()
  const at = fixture(state)
  const opening = at.open()
  const rejected = expect(opening).rejects.toThrow(state.current.kind === 'local' ? 'runtime didn’t start' : 'workspace did not connect')
  await vi.advanceTimersByTimeAsync(state.current.kind === 'local' ? 15_000 : 60_000)
  await rejected
  expect(at.off).toHaveBeenCalledOnce()
  expect(vi.getTimerCount()).toBe(0)
})

it('rejects a disconnect event without a problem while waiting for the port', async () => {
  const at = fixture(remote)
  const opening = at.open()
  at.emit({ ...remote, connection: 'disconnected' })
  await expect(opening).rejects.toThrow('The workspace disconnected.')
  expect(at.off).toHaveBeenCalledOnce()
})
