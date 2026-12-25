import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { WorkerReleaseState, WorkerSetup, WorkersHost } from '../../../../../src/workspaces/workers'
import { ServicesProvider } from '../../../../../src/renderer/data/Services'
import { useAddWorker } from '../../../../../src/renderer/features/settings/computer/useAddWorker'
import { fakeClient, fakeHost } from '../../../../fixtures'
import { servicesFor } from '../../../../render'

/*
 * Adding a worker, as its dialog's view model has it: an address it can read before it starts, each answer to a step
 * shown at once and told to main, the workspace's words where it won't sign the worker's key or make a code, and a setup that
 * ended put away as the dialog closes.
 */

const READY: WorkerReleaseState = { kind: 'ready', version: '0.2.0', base: 'https://example.invalid/host-v0.2.0' }

/** Main's end of adding a worker, which tells the window each change of its setup as the test says. */
const mainAdding = (more: Partial<WorkersHost> = {}) => {
  let tell: (setup: WorkerSetup | null) => void = () => undefined
  const host: WorkersHost = {
    release: vi.fn(async () => READY),
    setup: vi.fn(async () => null),
    setUp: vi.fn(async () => undefined),
    act: vi.fn(async () => undefined),
    onSetup: vi.fn((listener: (setup: WorkerSetup | null) => void) => {
      tell = listener
      return () => undefined
    }),
    signIn: vi.fn(async () => undefined),
    signInAct: vi.fn(async () => undefined),
    onSignIn: vi.fn(() => () => undefined),
    agents: vi.fn(async () => []),
    check: vi.fn(async () => null),
    uninstall: vi.fn(async () => ({ kind: 'done' as const, stays: [], rule: false })),
    reach: vi.fn(async () => ({ kind: 'unknown' as const })),
    ...more,
  }
  return { host, tell: (setup: WorkerSetup | null) => act(() => tell(setup)) }
}

const at = (phase: WorkerSetup['phase'], more: Partial<WorkerSetup> = {}): WorkerSetup => ({
  target: { target: 'build@box' },
  name: 'box',
  phase,
  at: 3,
  log: [],
  ...more,
})

/** The dialog open, once it has read what main kept of a setup: nothing. */
const adding = async (client: ReturnType<typeof fakeClient>['client'], workers: WorkersHost) => {
  const onClose = vi.fn()
  const services = servicesFor(client, fakeHost({ workers }))
  const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
  const hook = renderHook(() => useAddWorker({ open: true, here: true, workers: null, onClose, added: vi.fn() }), { wrapper })
  await act(async () => undefined)
  return { ...hook, onClose }
}

describe('adding a worker over SSH', () => {
  it('asks for an address it can read, shows the setup at once, and takes it back in main’s words where it won’t start', async () => {
    const main = mainAdding()
    const started = Promise.withResolvers<void>()
    vi.mocked(main.host.setUp).mockReturnValue(started.promise)
    const { result } = await adding(fakeClient().client, main.host)

    act(() => result.current.add())
    expect(result.current.addressError).toBe('Give its SSH address, as you would after ssh.')
    act(() => result.current.setAddress('not an address'))
    expect(result.current.addressError).toBeNull()
    act(() => result.current.add())
    expect(result.current.addressError).toBe('That isn’t an SSH address. Use a name from your SSH config, or user@host.')

    act(() => result.current.setAddress('ssh build@box:2222'))
    act(() => result.current.add())
    expect(result.current.setup).toMatchObject({ name: 'box', phase: 'running', at: 0 })
    expect(main.host.setUp).toHaveBeenCalledWith({ target: 'build@box', port: 2222 }, true)

    await act(async () => started.reject(new Error('Another worker is being added.')))
    expect(result.current.setup).toBeNull()
    expect(result.current.addressError).toBe('Another worker is being added.')
  })

  it('takes nothing from a setup asked for since, where the one before it won’t start', async () => {
    const main = mainAdding()
    const first = Promise.withResolvers<void>()
    vi.mocked(main.host.setUp).mockReturnValueOnce(first.promise)
    const { result } = await adding(fakeClient().client, main.host)
    act(() => result.current.setAddress('build@box'))
    act(() => result.current.add())
    act(() => result.current.setAddress('build@bench'))
    act(() => result.current.add())
    await act(async () => first.reject(new Error('It couldn’t be reached.')))
    expect(result.current.setup).toMatchObject({ name: 'bench', phase: 'running' })
    expect(result.current.addressError).toBeNull()
  })

  it('fails in the workspace’s words where it won’t sign the worker’s key, and tells main for its log', async () => {
    const main = mainAdding()
    const addWorker = vi.fn(async () => {
      throw new Error('The workspace is busy.')
    })
    const { result } = await adding(fakeClient({ addWorker }).client, main.host)

    main.tell(at('enroll', { publicKey: 'key_1', target: { target: 'build@box', port: 2222 } }))
    await waitFor(() => expect(result.current.setup?.phase).toBe('failed'))
    expect(addWorker).toHaveBeenCalledWith({ publicKey: 'key_1', name: 'box', ssh: 'build@box:2222' })
    expect(result.current.setup?.problem?.title).toBe('The workspace is busy.')
    expect(main.host.act).toHaveBeenCalledWith({ kind: 'unsigned', said: 'The workspace is busy.' })
  })

  it('shows each answer to a step at once, and tells main', async () => {
    const main = mainAdding()
    const { result } = await adding(fakeClient().client, main.host)

    main.tell(at('trust', { hostKey: { host: 'box', type: 'ssh-ed25519', fingerprint: 'SHA256:abc' } }))
    act(() => result.current.trust())
    expect(result.current.setup?.phase).toBe('running')
    expect(main.host.act).toHaveBeenLastCalledWith({ kind: 'trust' })

    main.tell(at('failed', { problem: { code: 'Unreachable' } }))
    act(() => result.current.again())
    expect(result.current.setup).toMatchObject({ phase: 'running', at: 0 })
    expect(main.host.act).toHaveBeenLastCalledWith({ kind: 'again' })
    act(() => result.current.stop())
    expect(main.host.act).toHaveBeenLastCalledWith({ kind: 'stop' })

    main.tell(at('done', { workerId: 'wkr_1' }))
    act(() => result.current.checkWorker())
    expect(result.current.setup?.checking).toBe(true)
    expect(main.host.act).toHaveBeenLastCalledWith({ kind: 'check' })
    main.tell(at('done', { workerId: 'wkr_1' }))
    act(() => result.current.allow())
    expect(result.current.setup?.checking).toBe(true)
    expect(main.host.act).toHaveBeenLastCalledWith({ kind: 'sandbox' })
    act(() => result.current.reach())
    expect(main.host.act).toHaveBeenLastCalledWith({ kind: 'reach' })
  })

  it('puts away a setup that ended as the dialog closes, and leaves one that goes on', async () => {
    const main = mainAdding()
    const { result, onClose } = await adding(fakeClient().client, main.host)

    main.tell(at('running'))
    act(() => result.current.close())
    expect(onClose).toHaveBeenCalledOnce()
    expect(main.host.act).not.toHaveBeenCalledWith({ kind: 'dismiss' })
    expect(result.current.setup?.phase).toBe('running')

    main.tell(at('failed', { problem: { code: 'Unreachable' } }))
    act(() => result.current.close())
    expect(main.host.act).toHaveBeenCalledWith({ kind: 'dismiss' })
    expect(result.current.setup).toBeNull()
  })
})

describe('adding a worker with a code', () => {
  it('says it couldn’t find out which release to install from, until Check again finds one', async () => {
    const release = vi.fn<WorkersHost['release']>().mockRejectedValueOnce(new Error('offline')).mockResolvedValue(READY)
    const main = mainAdding({ release })
    const createWorkerCode = vi.fn(async () => ({ code: 'althar-worker1.e30', expiresAt: Date.now() + 600_000 }))
    const { result } = await adding(fakeClient({ createWorkerCode }).client, main.host)

    act(() => result.current.setWay('code'))
    await waitFor(() =>
      expect(result.current.code?.failed).toBe('Couldn’t find out which release to install from. Check your connection, then check again.'),
    )
    expect(result.current.unavailable).toBeNull()

    act(() => result.current.check())
    expect(result.current.checking).toBe(true)
    await waitFor(() => expect(result.current.code?.command).toContain("join 'althar-worker1.e30'"))
    expect(release).toHaveBeenLastCalledWith(true)
    expect(result.current.checking).toBe(false)
  })

  it('keeps the workspace’s words while Check again asks it for a code, and says what it says then', async () => {
    const asked = Promise.withResolvers<{ code: string; expiresAt: number }>()
    const createWorkerCode = vi.fn().mockRejectedValueOnce(new Error('The workspace is busy.')).mockReturnValueOnce(asked.promise)
    const { result } = await adding(fakeClient({ createWorkerCode }).client, mainAdding().host)

    act(() => result.current.setWay('code'))
    await waitFor(() => expect(result.current.code?.failed).toBe('The workspace is busy.'))
    act(() => result.current.check())
    expect(result.current.checking).toBe(true)
    expect(result.current.code?.failed).toBe('The workspace is busy.')

    await act(async () => asked.reject(new Error('The workspace is still busy.')))
    expect(result.current.code?.failed).toBe('The workspace is still busy.')
    expect(result.current.checking).toBe(false)
  })

  it('shows only the code asked last, where the person left its way while one was asked again', async () => {
    const asked = Promise.withResolvers<{ code: string; expiresAt: number }>()
    const createWorkerCode = vi
      .fn()
      .mockRejectedValueOnce(new Error('The workspace is busy.'))
      .mockReturnValueOnce(asked.promise)
      .mockResolvedValueOnce({ code: 'althar-worker2.e30', expiresAt: Date.now() + 600_000 })
    const { result } = await adding(fakeClient({ createWorkerCode }).client, mainAdding().host)

    act(() => result.current.setWay('code'))
    await waitFor(() => expect(result.current.code?.failed).toBe('The workspace is busy.'))
    act(() => result.current.check())
    // Over SSH and back: the code's way asks afresh.
    act(() => result.current.setWay('ssh'))
    act(() => result.current.setWay('code'))
    await waitFor(() => expect(result.current.code?.command).toContain("join 'althar-worker2.e30'"))

    await act(async () => asked.resolve({ code: 'althar-worker1.e30', expiresAt: Date.now() + 600_000 }))
    expect(result.current.code?.command).toContain("join 'althar-worker2.e30'")
  })
})
