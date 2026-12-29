import { useQuery } from '@tanstack/react-query'
import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { WorkspaceWorker, WorkspaceWorkers } from '@althar/contracts'

import type { Host } from '../../../../src/renderer/data/Services'

import { keys } from '../../../../src/renderer/data/reads'
import { useServices } from '../../../../src/renderer/data/Services'
import {
  confirmTiming,
  forgetPressed,
  updateText,
  updatingWorkersOf,
  usePressed,
  useWorkerRelease,
  useWorkerUpdates,
  withIntents,
  workerUpdateOf,
} from '../../../../src/renderer/shared/computers/workerUpdates'
import { fakeClient, fakeHost } from '../../../fixtures'
import { withServices } from '../../../render'

/*
 * An update pressed holds over the reads until one the workspace answered after
 * taking it says so: a read that went out before the workspace recorded it (the
 * poll, a refresh) can't put Update back, for each of several workers asked
 * at once; and a Cancel the workspace refused, as the update had started, says so
 * on it.
 */

const worker = (workerId: string, more: Partial<WorkspaceWorker> = {}): WorkspaceWorker => ({
  workerId,
  name: workerId,
  connected: true,
  busy: false,
  providers: ['codex'],
  projects: [],
  task: null,
  release: '0.2.2',
  updatesOnRequest: true,
  ...more,
})
const workspace = (...workers: WorkspaceWorker[]): WorkspaceWorkers => ({ enabled: true, workers })

/** Settled from outside: a read or a command the test answers when it likes. */
const later = <T,>() => {
  let settle: (value: T) => void = () => undefined
  let refuse: (error: Error) => void = () => undefined
  const promise = new Promise<T>((resolve, reject) => {
    settle = resolve
    refuse = reject
  })
  return { promise, settle, refuse }
}

function Probe() {
  const { client } = useServices()
  const read = useQuery({ queryKey: keys.workers, queryFn: () => client.getWorkers(), staleTime: 0, retry: false })
  const pressed = usePressed()
  const updates = useWorkerUpdates()
  return (
    <div>
      <p data-testid="held">{pressed.intents.size}</p>
      {updatingWorkersOf(read.data ?? null, '0.3.0', pressed).map((one) => (
        <p key={one.id} data-testid={one.id}>
          {one.update?.state ?? 'none'}
          {one.update?.state === 'running' && one.update.note !== undefined ? `: ${one.update.note}` : ''}
        </p>
      ))}
      <button type="button" onClick={() => updates.update(['a', 'b'])}>
        Update both
      </button>
      <button type="button" onClick={() => updates.cancel('a')}>
        Cancel a
      </button>
      <button type="button" onClick={() => updates.update(['a'], true)}>
        Update a anyway
      </button>
      <button type="button" onClick={() => void read.refetch()}>
        Read
      </button>
    </div>
  )
}

const state = (id: string) => screen.getByTestId(id).textContent

beforeEach(() => {
  act(() => forgetPressed())
  Object.assign(confirmTiming, { firstMs: 5, maxMs: 20 })
})

describe('the release its workspace brings it to', () => {
  function Release() {
    const { client } = useServices()
    const read = useQuery({ queryKey: keys.workers, queryFn: () => client.getWorkers(), staleTime: 0, retry: false })
    return <p data-testid="release">{useWorkerRelease(read.data) ?? 'none'}</p>
  }

  it('is the workspace’s own where it names one, never a newer one published', async () => {
    const release = vi.fn(async () => ({ kind: 'ready' as const, version: '0.4.0' }))
    const { client } = fakeClient({ getWorkers: vi.fn(async () => ({ ...workspace(worker('a')), release: '0.3.0' })) })
    withServices(<Release />, client, fakeHost({ workers: { release } as unknown as NonNullable<Host['workers']> }))
    await waitFor(() => expect(screen.getByTestId('release').textContent).toBe('0.3.0'))
    expect(release).not.toHaveBeenCalled()
    // A worker on it already has no update; one behind it is offered it, and one ahead too: one release for both.
    expect(workerUpdateOf(worker('a', { release: '0.3.0' }), '0.3.0')).toBeUndefined()
    expect(workerUpdateOf(worker('a', { release: '0.2.2' }), '0.3.0')).toMatchObject({ state: 'offer', to: '0.3.0' })
  })
})

describe('what was pressed, over the reads', () => {
  it('lays an update asked over a read that doesn’t say it yet, and a Cancel over one that still does', () => {
    const read = workspace(worker('a'), worker('b', { update: { state: 'asked' } }), worker('c', { update: { state: 'started' } }))
    const laid = withIntents(
      read,
      new Map([
        ['a', 'update'],
        ['b', 'cancel'],
        ['c', 'cancel'],
      ] as const),
    )
    expect(laid?.workers.map((one) => one.update?.state)).toEqual(['asked', undefined, 'started'])
    expect(withIntents(read, new Map())).toBe(read)
  })

  it('keeps several workers asked through a read sent before the workspace recorded them, until fresh reads say so', async () => {
    const reads = [later<WorkspaceWorkers>(), later<WorkspaceWorkers>(), later<WorkspaceWorkers>(), later<WorkspaceWorkers>()]
    let call = 0
    const asks = { a: later<void>(), b: later<void>() }
    const { client } = fakeClient({
      getWorkers: vi.fn(() => (reads[call++] ?? later<WorkspaceWorkers>()).promise),
      updateWorker: vi.fn(({ workerId: id }: { workerId: string }) => asks[id as 'a' | 'b'].promise),
    })
    withServices(<Probe />, client)
    act(() => reads[0]?.settle(workspace(worker('a'), worker('b'))))
    await waitFor(() => expect(state('a')).toBe('offer'))

    // Asked at once, and never said to be got before its updater runs.
    await userEvent.click(screen.getByRole('button', { name: 'Update both' }))
    expect([state('a'), state('b')]).toEqual(['afterTask', 'afterTask'])
    // The poll goes out before the workspace has recorded either, and comes back saying neither: both stay asked.
    await userEvent.click(screen.getByRole('button', { name: 'Read' }))
    await act(async () => reads[1]?.settle(workspace(worker('a'), worker('b'))))
    expect([state('a'), state('b')]).toEqual(['afterTask', 'afterTask'])

    // The workspace took a's, and told it: a read sent after says it; b's still holds as pressed, though that read doesn't have it.
    await act(async () => asks.a.settle())
    await act(async () => reads[2]?.settle(workspace(worker('a', { update: { state: 'started' } }), worker('b'))))
    expect([state('a'), state('b')]).toEqual(['running', 'afterTask'])
    await act(async () => asks.b.settle())
    await act(async () =>
      reads[3]?.settle(workspace(worker('a', { update: { state: 'started' } }), worker('b', { update: { state: 'started' } }))),
    )
    await waitFor(() => expect(client.getWorkers).toHaveBeenCalledTimes(4))
    expect([state('a'), state('b')]).toEqual(['running', 'running'])
  })

  it('shows an update asked anyway under way at once, and asks the workspace for it anyway', async () => {
    const atWork = worker('a', {
      busy: true,
      task: { taskId: 't', threadId: 'th', title: 'Payout export', project: 'P' },
      update: { state: 'waiting' },
    })
    const ask = later<void>()
    const { client } = fakeClient({
      getWorkers: vi.fn(async () => workspace(atWork)),
      updateWorker: vi.fn(() => ask.promise),
    })
    withServices(<Probe />, client)
    await waitFor(() => expect(state('a')).toBe('afterTask'))
    await userEvent.click(screen.getByRole('button', { name: 'Update a anyway' }))
    expect(state('a')).toBe('running')
    expect(client.updateWorker).toHaveBeenCalledWith({ workerId: 'a', anyway: true })
    expect(withIntents(workspace(atWork), new Map([['a', 'anyway']]))?.workers[0]?.update).toEqual({ state: 'started' })
  })

  it('says on the update under way that a Cancel came too late, where it was pressed', async () => {
    let read = workspace(
      worker('a', { busy: true, task: { taskId: 't', threadId: 'th', title: 'Payout export', project: 'P' }, update: { state: 'asked' } }),
    )
    const { client } = fakeClient({
      getWorkers: vi.fn(async () => read),
      cancelWorkerUpdate: vi.fn(async () => {
        // Its task ended and the workspace told it meanwhile.
        read = workspace(worker('a', { update: { state: 'started' } }))
        throw new Error('Its update has started already, or wasn’t asked for.')
      }),
    })
    withServices(<Probe />, client)
    await waitFor(() => expect(state('a')).toBe('afterTask'))
    await userEvent.click(screen.getByRole('button', { name: 'Cancel a' }))
    await waitFor(() => expect(state('a')).toBe(`running: ${updateText.cancelRefused}`))
  })

  it('holds a press the workspace took through a confirming read that failed, until one comes in', async () => {
    const asked = worker('a', {
      busy: true,
      task: { taskId: 't', threadId: 'th', title: 'Payout export', project: 'P' },
      update: { state: 'asked' },
    })
    // The workspace's own record, and whether its reads get through, as the test says.
    let record: WorkspaceWorkers = workspace(worker('a'), worker('b'))
    let down = false
    const { client } = fakeClient({
      getWorkers: vi.fn(async () => {
        if (down) throw new Error('The connection dropped.')
        return record
      }),
      updateWorker: vi.fn(async () => {
        record = workspace(worker('a', { update: { state: 'started' } }), worker('b', { update: { state: 'started' } }))
        down = true
      }),
      cancelWorkerUpdate: vi.fn(async () => {
        const { update: _, ...gone } = asked
        record = workspace(gone, worker('b'))
        down = true
      }),
    })
    withServices(<Probe />, client)
    await waitFor(() => expect(state('a')).toBe('offer'))

    // Update: taken, then its read fails; it stays asked, never Update again, until a read comes in.
    await userEvent.click(screen.getByRole('button', { name: 'Update both' }))
    await waitFor(() => expect(vi.mocked(client.getWorkers).mock.calls.length).toBeGreaterThan(3))
    expect([state('a'), state('b')]).toEqual(['afterTask', 'afterTask'])
    expect(screen.getByTestId('held').textContent).toBe('2')
    act(() => {
      down = false
    })
    await waitFor(() => expect(screen.getByTestId('held').textContent).toBe('0'))
    expect([state('a'), state('b')]).toEqual(['running', 'running'])

    // Cancel: taken, then its read fails; Cancel doesn't come back, until a read says it's gone.
    act(() => {
      record = workspace(asked, worker('b'))
    })
    await userEvent.click(screen.getByRole('button', { name: 'Read' }))
    await waitFor(() => expect(state('a')).toBe('afterTask'))
    const before = vi.mocked(client.getWorkers).mock.calls.length
    await userEvent.click(screen.getByRole('button', { name: 'Cancel a' }))
    await waitFor(() => expect(vi.mocked(client.getWorkers).mock.calls.length).toBeGreaterThan(before + 1))
    expect(state('a')).toBe('offer')
    expect(screen.getByTestId('held').textContent).toBe('1')
    act(() => {
      down = false
    })
    await waitFor(() => expect(screen.getByTestId('held').textContent).toBe('0'))
    expect(state('a')).toBe('offer')
  })

  it('says nothing of a press refused once another was made after it', async () => {
    const update = later<void>()
    const cancel = later<void>()
    const { client } = fakeClient({
      getWorkers: vi.fn(async () => workspace(worker('a'), worker('b'))),
      updateWorker: vi.fn(() => update.promise),
      cancelWorkerUpdate: vi.fn(() => cancel.promise),
    })
    withServices(<Probe />, client)
    await waitFor(() => expect(state('a')).toBe('offer'))
    await userEvent.click(screen.getByRole('button', { name: 'Update a anyway' }))
    await userEvent.click(screen.getByRole('button', { name: 'Cancel a' }))
    // Taken back: why the update was refused is nobody's to hear.
    await act(async () => update.refuse(new Error('It is offline.')))
    expect(state('a')).toBe('offer')
    // Asked again: the Cancel refused late takes nothing from it.
    vi.mocked(client.updateWorker).mockReturnValue(new Promise(() => undefined))
    await userEvent.click(screen.getByRole('button', { name: 'Update a anyway' }))
    await act(async () => cancel.refuse(new Error('Too late.')))
    expect(state('a')).toBe('running')
  })
})
