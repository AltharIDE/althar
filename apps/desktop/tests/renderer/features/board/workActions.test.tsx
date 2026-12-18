import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type BoardTask } from '@althar/contracts'

import { useStoredBoard } from '../../../../src/renderer/data/boards'
import { messageOf } from '../../../../src/renderer/data/client'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { useWorkActions } from '../../../../src/renderer/features/board/useWorkActions'
import { unmovedText } from '../../../../src/renderer/shared/calls/calls'
import { card, change, changed, fakeClient } from '../../../fixtures'
import { servicesFor, storeSettled } from '../../../render'

/*
 * What the person does from a card, on the board or the workspace, as it shows from the press (docs/decisions/foundations.md,
 * The UI is instant): Done, Keep for later and Abandon move the card at once, a press held over it in the window's
 * store until what it caused arrives, whatever the store reads meanwhile, and come back with a line where they didn't
 * go through; the others keep the card busy until their answer.
 */

const task = (overrides: Partial<BoardTask> = {}): BoardTask => ({
  ...card(),
  state: 'open',
  createdAt: '2026-10-01T09:00:00.000Z',
  settledAt: null,
  changed: null,
  here: [],
  ...overrides,
})

/** An answer the test gives when it says, as a busy runtime's. */
const later = <A = void,>() => {
  let settle: { resolve: (value: A) => void; reject: (failure: unknown) => void } = { resolve: () => undefined, reject: () => undefined }
  const promise = new Promise<A>((resolve, reject) => (settle = { resolve, reject }))
  return { promise, ...settle }
}

const ready = task({ taskId: 't1', threadId: 'th1', phase: 'ready', kind: 'plain' })

type Settles = 'markTaskDone' | 'keepTaskForLater' | 'abandonTask'

/**
 * The actions over a project's board as the store holds it, its tasks as the runtime has them (`read`), which the store
 * reads as a change says so. Every phase each task showed is kept, in order, to say it never flashed back.
 */
const actions = (tasks: ReadonlyArray<BoardTask> = [ready]) => {
  let now = tasks
  const { client, emit, cursor } = fakeClient({ getBoard: vi.fn(async () => ({ cursor: 1, tasks: now, calls: [], settledTotal: 0 })) })
  const services = servicesFor(client)
  const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
  const shown: Array<Record<string, string | undefined>> = []
  const view = renderHook(
    () => {
      const { board } = useStoredBoard('p1')
      const model = useWorkActions(board?.tasks ?? null)
      shown.push(Object.fromEntries((board?.tasks ?? []).map((one) => [one.taskId, one.phase])))
      return { board, ...model }
    },
    { wrapper },
  )
  const phase = (taskId = 't1') => view.result.current.board?.tasks.find((one) => one.taskId === taskId)?.phase
  /** Each phase a task showed, from its first read on, once for each time it changed. */
  const phases = (taskId = 't1') => shown.map((one) => one[taskId]).filter((one, at, all) => one !== undefined && one !== all[at - 1])
  /** The runtime has the tasks so, and says a task's card changed, naming the command that did it where one did. */
  const read = (next: ReadonlyArray<BoardTask>, command?: string, taskId = 't1') => {
    now = next
    act(() => emit({ ...changed('card', taskId, 'th1'), ...(command === undefined ? {} : { command }) }))
  }
  /** The command a press of `call` was sent under, that many presses back. */
  const commandOf = (call: Settles, at = 0) => {
    const [sent] = vi.mocked(client[call]).mock.calls[at] ?? []
    return (sent as { commandId: string }).commandId
  }
  /** Waits out what the store reads again after the changes emitted. */
  const settle = () => storeSettled(services, cursor(), { projectId: 'p1' })
  return { client, services, ...view, phase, phases, read, commandOf, settle }
}

/** The board read, as it shows before anything is pressed. */
const shown = async (view: ReturnType<typeof actions>) => waitFor(() => expect(view.phase()).toBeDefined())

describe('Done and Keep for later, from a card', () => {
  it.each([
    ['Done', 'markDone', 'markTaskDone', 'settled'],
    ['Keep for later', 'keep', 'keepTaskForLater', 'kept'],
  ] as const)(
    'moves the card from %s’s press, through a read from before it, until what it caused arrives',
    async (_name, press, call, to) => {
      const view = actions()
      await shown(view)
      const answer = later()
      vi.mocked(view.client[call]).mockReturnValue(answer.promise)
      let went: Promise<boolean> = Promise.resolve(false)
      act(() => void (went = view.result.current[press]('t1')))
      expect(view.phase()).toBe(to)
      // A read from before the runtime has it: the card stays where it went.
      view.read([ready])
      await view.settle()
      expect(view.phase()).toBe(to)
      await act(async () => answer.resolve())
      expect(view.phase()).toBe(to)
      // What it caused arrives: from then on, the workspace's card says where it is.
      view.read([{ ...ready, phase: to }], view.commandOf(call))
      expect(await went).toBe(true)
      await waitFor(() => expect(view.result.current.settling.has('t1')).toBe(false))
      view.read([{ ...ready, phase: 'running' }])
      await waitFor(() => expect(view.phase()).toBe('running'))
      // It never showed where it was before the press once pressed.
      expect(view.phases()).toEqual(['ready', to, 'running'])
    },
  )

  it('brings the card back where the runtime answered but the task didn’t move, saying so on it', async () => {
    const view = actions()
    await shown(view)
    let went: Promise<boolean> = Promise.resolve(true)
    act(() => void (went = view.result.current.markDone('t1')))
    await waitFor(() => expect(view.client.markTaskDone).toHaveBeenCalled())
    view.read([ready], view.commandOf('markTaskDone'))
    expect(await went).toBe(false)
    expect(view.phase()).toBe('ready')
    await waitFor(() => expect(view.result.current.failed['t1']?.message).toBe(unmovedText.other))
  })

  it('brings a card back that reads under way, saying only that it stays: under way says nothing of why', async () => {
    const view = actions()
    await shown(view)
    let went: Promise<boolean> = Promise.resolve(true)
    act(() => void (went = view.result.current.keep('t1')))
    await waitFor(() => expect(view.client.keepTaskForLater).toHaveBeenCalled())
    view.read([{ ...ready, phase: 'running' }], view.commandOf('keepTaskForLater'))
    expect(await went).toBe(false)
    await waitFor(() => expect(view.result.current.failed['t1']?.message).toBe(unmovedText.other))
  })

  it('brings a kept card back where its pull request is open, saying so rather than that something opened', async () => {
    const view = actions()
    await shown(view)
    let went: Promise<boolean> = Promise.resolve(true)
    act(() => void (went = view.result.current.keep('t1')))
    await waitFor(() => expect(view.client.keepTaskForLater).toHaveBeenCalled())
    view.read([{ ...ready, change: change() }], view.commandOf('keepTaskForLater'))
    expect(await went).toBe(false)
    expect(view.phase()).toBe('ready')
    await waitFor(() => expect(view.result.current.failed['t1']?.message).toBe(unmovedText.pullOpen))
  })

  it('brings a stale card back where its pull request opened before Keep, with the runtime’s refusal, at once', async () => {
    // Pressed on a card read before its pull request opened: the runtime refuses, and nothing need be read to say so.
    const view = actions()
    await shown(view)
    vi.mocked(view.client.keepTaskForLater).mockRejectedValue(
      new ApiError({ reason: 'TaskRefused', why: 'pull_open', message: unmovedText.pullOpen }),
    )
    let went = true
    await act(async () => {
      went = await view.result.current.keep('t1')
    })
    expect(went).toBe(false)
    expect(view.phase()).toBe('ready')
    expect(view.result.current.settling.has('t1')).toBe(false)
    expect(view.result.current.failed['t1']?.message).toBe(unmovedText.pullOpen)
  })

  it('brings the card back where the runtime refused, saying why on it', async () => {
    const view = actions()
    await shown(view)
    vi.mocked(view.client.keepTaskForLater).mockRejectedValue(
      new ApiError({ reason: 'NotFound', message: 'That task isn’t there any more.' }),
    )
    await act(() => view.result.current.keep('t1'))
    expect(view.phase()).toBe('ready')
    expect(view.result.current.failed['t1']?.message).toBe('That task isn’t there any more.')
  })

  it('holds the card where it went when the answer was lost, until the workspace says it ran, never back meanwhile', async () => {
    const view = actions()
    await shown(view)
    vi.mocked(view.client.markTaskDone).mockRejectedValue(new Error('The connection closed.'))
    let went: Promise<boolean> = Promise.resolve(false)
    act(() => void (went = view.result.current.markDone('t1')))
    await waitFor(() => expect(view.client.markTaskDone).toHaveBeenCalled())
    // A read from before the workspace has it changes nothing: whether it ran is the workspace's to say.
    view.read([ready])
    await view.settle()
    expect(view.phase()).toBe('settled')
    view.read([{ ...ready, phase: 'settled' }], view.commandOf('markTaskDone'))
    expect(await went).toBe(true)
    expect(view.result.current.failed['t1']).toBeUndefined()
    expect(view.phases()).toEqual(['ready', 'settled'])
  })

  it('brings a card back whose answer was lost where the workspace says it didn’t run, with why it was lost', async () => {
    const view = actions()
    await shown(view)
    const lost = new Error('The connection closed.')
    vi.mocked(view.client.markTaskDone).mockRejectedValue(lost)
    let went: Promise<boolean> = Promise.resolve(true)
    act(() => void (went = view.result.current.markDone('t1')))
    await waitFor(() => expect(view.client.markTaskDone).toHaveBeenCalled())
    view.read([ready], view.commandOf('markTaskDone'))
    expect(await went).toBe(false)
    expect(view.phase()).toBe('ready')
    await waitFor(() => expect(view.result.current.failed['t1']?.message).toBe(messageOf(lost)))
  })

  it('settles a row abandoned from Up next at once, as abandoned, and brings it back where the runtime refused', async () => {
    const planned = { ...ready, phase: 'planned' as const }
    const view = actions([planned])
    await shown(view)
    const answer = later()
    vi.mocked(view.client.abandonTask).mockReturnValue(answer.promise)
    let went: Promise<boolean> = Promise.resolve(true)
    act(() => void (went = view.result.current.abandon('t1')))
    expect(view.client.abandonTask).toHaveBeenCalledWith({ taskId: 't1', commandId: expect.any(String) })
    expect(view.result.current.board?.tasks.find((one) => one.taskId === 't1')).toMatchObject({ phase: 'settled', state: 'abandoned' })
    await act(async () => answer.reject(new ApiError({ reason: 'NotFound', message: 'Gone.' })))
    expect(await went).toBe(false)
    expect(view.phase()).toBe('planned')
    expect(view.result.current.failed['t1']?.message).toBe('Gone.')
  })

  it('keeps each of two cards moved at once by its own press, whichever answers first', async () => {
    const other = task({ taskId: 't2', threadId: 'th2', phase: 'ready', kind: 'plain' })
    const view = actions([ready, other])
    await shown(view)
    const first = later()
    const second = later()
    vi.mocked(view.client.markTaskDone).mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    act(() => {
      void view.result.current.markDone('t1')
      void view.result.current.markDone('t2')
    })
    const phases = () => [view.phase('t1'), view.phase('t2')]
    expect(phases()).toEqual(['settled', 'settled'])
    await act(async () => second.reject(new ApiError({ reason: 'NotFound', message: 'Gone.' })))
    expect(phases()).toEqual(['settled', 'ready'])
    await act(async () => first.resolve())
    expect(phases()).toEqual(['settled', 'ready'])
  })
})

describe('a card’s other presses', () => {
  it('keep it busy from the press, past the answer, until what it caused arrives', async () => {
    const view = actions()
    await shown(view)
    const answer = later()
    vi.mocked(view.client.push).mockReturnValue(answer.promise)
    let went: Promise<boolean> = Promise.resolve(false)
    act(() => void (went = view.result.current.push('t1', 'abc')))
    expect(view.result.current.pushing.has('t1')).toBe(true)
    expect(view.client.push).toHaveBeenCalledWith({ commandId: expect.any(String), taskId: 't1', head: 'abc' })
    await act(async () => answer.resolve())
    expect(view.result.current.pushing.has('t1')).toBe(true)
    // A change that names it: the card as the workspace has it since.
    const [sent] = vi.mocked(view.client.push).mock.calls[0] ?? []
    view.read([ready], sent?.commandId)
    expect(await went).toBe(true)
    await waitFor(() => expect(view.result.current.pushing.has('t1')).toBe(false))
  })
})
