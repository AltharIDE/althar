import { act, renderHook, waitFor } from '@testing-library/react'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type BoardCall, type BoardSnapshot, type BoardTask, isAside, type PlanStep } from '@althar/contracts'

import type { Client } from '../../../../src/renderer/data/client'
import { lanesOf } from '../../../../src/renderer/features/board/lanes'
import { asidesOf, asideWords, useAsideMoves, useAsides, withOpenAside } from '../../../../src/renderer/features/project/Asides'
import { asideTitle } from '../../../../src/renderer/shared/tasks/asideTitle'
import { fakeClient } from '../../../fixtures'
import { makeQueryClient } from '../../../../src/renderer/data/reads'

/*
 * Asides (docs/decisions/tasks.md, "Asides"): the pills' asides, those left a
 * week apart, and what a new one is titled and opens with.
 */

/** An aside on the board, as much of one as the pills read. */
const boardTask = (one: Partial<BoardTask>): BoardTask =>
  ({ threadId: `th-${one.taskId}`, phase: 'ready', scratch: true, createdAt: '2026-11-11T11:00:00.000Z', ...one }) as BoardTask

const NOW = Date.parse('2026-11-11T12:00:00Z')
const ago = (days: number) => new Date(NOW - days * 24 * 60 * 60 * 1000).toISOString()

describe('asides', () => {
  it('keeps the latest apart from those left a week, by their latest exchange or else when they began', () => {
    const { recent, older } = asidesOf(
      [
        boardTask({
          taskId: 'a1',
          title: 'Why does the retry back off twice?',
          phase: 'running',
          latest: { at: ago(0), by: 'lead', said: 'In two places.' },
        }),
        boardTask({ taskId: 'a2', title: 'Name for the export', createdAt: ago(2) }),
        boardTask({ taskId: 'a3', title: 'Is the webhook checked twice?', latest: { at: ago(9), by: 'person', said: 'Thanks.' } }),
      ],
      NOW,
    )
    expect(recent).toEqual([
      { id: 'a1', title: 'Why does the retry back off twice?', said: 'In two places.', running: true },
      { id: 'a2', title: 'Name for the export' },
    ])
    expect(older).toEqual([{ id: 'a3', title: 'Is the webhook checked twice?', said: 'Thanks.' }])
  })

  it('titles a new one by its first line, cut at a word, and opens it with what it quotes above the person’s words', () => {
    expect(asideTitle('Which file holds the retry?\nAnd why twice?')).toBe('Which file holds the retry?')
    // As long as a task's title may be, so naming it from its first words is never refused.
    const long = asideTitle(`${'word '.repeat(30)}end`)
    expect(long.length).toBeLessThanOrEqual(60)
    expect(long.endsWith('word…')).toBe(true)
    expect(asideWords('Which is safe to drop?', 'It backs off in two places.\nThe client waits.')).toBe(
      '> It backs off in two places.\n> The client waits.\n\nWhich is safe to drop?',
    )
    // A blank line in what it quotes stays in the quote, as a composer's quote has it.
    expect(asideWords('Which?', 'It backs off.\n\nThe client waits.')).toBe('> It backs off.\n>\n> The client waits.\n\nWhich?')
    expect(asideWords('Just this', null)).toBe('Just this')
  })

  it('puts a new one first, by the id it keeps, before the board has it and after, and shows one left unsaid only while open', () => {
    const asides = [
      boardTask({ taskId: 'a1', title: 'Why does the retry back off twice?', latest: { at: ago(0), by: 'lead', said: 'Twice.' } }),
      // Opened with +, nothing said in it yet: its lead waits for the person's words, and isn't at work.
      boardTask({ taskId: 'a2', title: '', phase: 'running', unsaid: true }),
    ]
    // Not open, it takes no pill; + opens it again.
    expect(asidesOf(asides, NOW).recent.map((aside) => aside.id)).toEqual(['a1'])
    // Open, its one pill comes first, as it did before the board had it, untitled and not at work.
    expect(asidesOf(asides, NOW, { open: 'a2', first: 'a2' }).recent).toEqual([
      { id: 'a2', title: '' },
      { id: 'a1', title: 'Why does the retry back off twice?', said: 'Twice.' },
    ])
    expect(asidesOf([asides[0] as BoardTask], NOW, { open: 'a9', first: 'a9' }).recent.map((aside) => aside.id)).toEqual(['a9', 'a1'])
    // Its first words sent, a board read from before them still says it is unsaid: it keeps its pill, and its place.
    expect(asidesOf(asides, NOW, { open: 'a2', first: 'a2' }).recent.map((aside) => aside.id)).toEqual(['a2', 'a1'])
    expect(asidesOf(asides, NOW, { open: 'a1', first: 'a2' }).recent.map((aside) => aside.id)).toEqual(['a2', 'a1'])
  })
})

/** A board of these tasks, as much of one as the asides read. */
const boardOf = (tasks: ReadonlyArray<BoardTask>, cursor = 1) => ({ cursor, tasks, calls: [], settledTotal: 0 }) as BoardSnapshot

const LEAD: PlanStep = { key: 'implement', agentId: 'claude-code', model: 'opus', effort: 'high', skipped: false }

/** The pane's asides as the project's screen has them: the person's moves over the board, and the asides drawn from that. */
const useScreen = (
  client: Client,
  props: { board: BoardSnapshot; lead: PlanStep; onTask?: (threadId: string) => void; onTaskRefused?: (threadId: string) => void },
) => {
  const [cache] = useState(makeQueryClient)
  const moves = useAsideMoves(client, props.board, 'p1')
  const tasks = moves.over?.tasks ?? []
  // Scratch as its lanes have it: an aside that waits on the person is under Needs you instead.
  const scratch = tasks.filter(isAside)
  const asides = useAsides({
    client,
    cache,
    projectId: 'p1',
    lead: props.lead,
    scratch,
    tasks,
    moves,
    onTask: props.onTask ?? (() => {}),
    onTaskRefused: props.onTaskRefused ?? (() => {}),
  })
  return {
    moves,
    asides,
    scratch,
    pills: asidesOf(withOpenAside(scratch, asides.open, tasks), NOW, {
      open: asides.open.kind === 'coordinator' ? null : asides.open.taskId,
      first: asides.first,
      ...(asides.title === undefined ? {} : { title: asides.title }),
    }).recent,
    cache,
  }
}

describe('moves on asides', () => {
  const said = boardTask({ taskId: 'a1', title: 'Hi', phase: 'ready', latest: { at: ago(0), by: 'lead', said: 'Hello.' } })

  it.each(['clear', 'task'] as const)('keeps an agreed %s when an older board read arrives, and accepts a newer reopening', (move) => {
    const { client } = fakeClient()
    const initial = boardOf([said], 10)
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: initial },
    })
    act(() => (move === 'clear' ? result.current.asides.clear(['a1']) : result.current.asides.makeTask('a1')))
    const agreed = move === 'clear' ? { ...said, phase: 'settled' as const } : { ...said, scratch: false }
    rerender({ board: boardOf([agreed], 11) })
    expect(result.current.moves.moving.size).toBe(0)
    expect(result.current.pills).toEqual([])
    // The optimistic mask is gone, but a read started before the move must not put its pill back.
    rerender({ board: initial })
    expect(result.current.pills).toEqual([])
    // A real later reopening is still the board's to show.
    rerender({ board: boardOf([said], 12) })
    expect(result.current.pills.map((pill) => pill.id)).toEqual(['a1'])
  })

  it('starts a different project from its own board even when its cursor is lower', () => {
    const { client } = fakeClient()
    const { result, rerender } = renderHook(
      (props: { board: BoardSnapshot | null; projectId: string }) => useAsideMoves(client, props.board, props.projectId),
      { initialProps: { board: boardOf([said], 10) as BoardSnapshot | null, projectId: 'p1' } },
    )
    rerender({ board: null, projectId: 'p2' })
    expect(result.current.over).toBeNull()
    const other = boardOf([{ ...said, taskId: 'other' }], 1)
    rerender({ board: other, projectId: 'p2' })
    expect(result.current.over).toBe(other)
  })

  it('clears one at once, keeps it gone until the board says so, and brings it back with why where the runtime refused', async () => {
    let refuse = false
    const { client } = fakeClient({
      markTaskDone: vi.fn(async () => {
        if (refuse) throw new ApiError({ reason: 'conflict', message: 'Althar is still starting it.' })
      }),
    })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([said]) },
    })
    act(() => result.current.asides.pick('a1'))
    expect(result.current.asides.open.kind).toBe('aside')
    // Pressed: its pill goes, and the pane is the coordinator's, in the same frame.
    act(() => result.current.asides.clear(['a1']))
    expect(result.current.pills).toEqual([])
    expect(result.current.asides.open.kind).toBe('coordinator')
    expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: 'a1' })
    // A read of the board from before the runtime took it still has it on Scratch: it stays gone.
    rerender({ board: boardOf([{ ...said }]) })
    expect(result.current.pills).toEqual([])
    // The board says it settled: the board's again.
    rerender({ board: boardOf([{ ...said, phase: 'settled' }]) })
    expect(result.current.moves.moving.size).toBe(0)
    expect(result.current.pills).toEqual([])

    // Refused, it comes back, and the line says why.
    const other = boardTask({ taskId: 'a2', title: 'Retry', latest: { at: ago(0), by: 'lead', said: 'Twice.' } })
    rerender({ board: boardOf([other]) })
    refuse = true
    act(() => result.current.asides.clear(['a2']))
    expect(result.current.pills).toEqual([])
    await waitFor(() => expect(result.current.pills.map((pill) => pill.id)).toEqual(['a2']))
    expect(result.current.moves.failed).toBe('Couldn’t clear “Retry”. Althar is still starting it.')
    act(() => result.current.moves.dismiss())
    expect(result.current.moves.failed).toBeNull()
    // An aside that couldn't start says why the same way, its words back in the composer.
    act(() => result.current.moves.startFailed(new ApiError({ reason: 'conflict', message: 'Codex is signed out.' })))
    expect(result.current.moves.failed).toBe('Couldn’t start the aside. Codex is signed out.')
  })

  it('brings one back with why where the runtime answered without settling it, by a read of the board after its answer', async () => {
    const retry = boardTask({ taskId: 'a2', title: 'Retry', state: 'open', latest: { at: ago(0), by: 'lead', said: 'Twice.' } })
    const { client } = fakeClient({ getBoard: vi.fn(async () => boardOf([retry])) })
    const { result } = renderHook(() => useScreen(client, { board: boardOf([retry]), lead: LEAD }))
    act(() => result.current.asides.clear(['a2']))
    expect(result.current.pills).toEqual([])
    await waitFor(() => expect(result.current.moves.failed).toBe('Couldn’t clear “Retry”. Something of it is still open.'))
    expect(result.current.pills.map((pill) => pill.id)).toEqual(['a2'])
  })

  it('keeps one cleared where the board read after the answer has it settled but its card not worked out again yet', async () => {
    const retry = boardTask({ taskId: 'a2', title: 'Retry', state: 'open', phase: 'running' })
    // Its card as the board worked it out as it settled, its lead not yet stopped: at work, though the task is done.
    const getBoard = vi.fn(async () => boardOf([{ ...retry, state: 'done', settledAt: '2026-11-11T11:30:00.000Z' }]))
    const { client } = fakeClient({ getBoard })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([retry]) },
    })
    act(() => result.current.asides.clear(['a2']))
    await waitFor(() => expect(getBoard).toHaveBeenCalled())
    // Its read answered: nothing says it failed, and it stays gone until the board works its card out again, settled.
    await act(async () => {
      await getBoard.mock.results[0]?.value
    })
    expect(result.current.moves.failed).toBeNull()
    expect(result.current.pills).toEqual([])
    rerender({ board: boardOf([{ ...retry, state: 'done', phase: 'settled' }]) })
    expect(result.current.moves.moving.size).toBe(0)
    expect(result.current.pills).toEqual([])
  })

  it('leaves two cleared whose reads of the board overlap: neither comes back, and no line says so', async () => {
    // Each clear's read of the board answers only when the test says, the second before the first.
    const reads: Array<(board: BoardSnapshot) => void> = []
    const { client } = fakeClient({ getBoard: vi.fn(() => new Promise<BoardSnapshot>((answer) => reads.push(answer))) })
    const two = [said, boardTask({ taskId: 'a2', title: 'Retry', latest: { at: ago(0), by: 'lead', said: 'Twice.' } })]
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf(two) },
    })
    act(() => result.current.asides.clear(['a1']))
    act(() => result.current.asides.clear(['a2']))
    expect(result.current.pills).toEqual([])
    await waitFor(() => expect(reads).toHaveLength(2))
    const settled = boardOf(two.map((task) => ({ ...task, phase: 'settled' as const })))
    await act(async () => reads[1]?.(settled))
    // A read of the board from before either clear lands meanwhile.
    rerender({ board: boardOf(two) })
    expect(result.current.pills).toEqual([])
    await act(async () => reads[0]?.(settled))
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
  })

  it('holds one cleared before it began, waiting for its checkout, at once: Up next, its card gone, as the runtime holds it', async () => {
    const { client } = fakeClient()
    // One waits for a file git won't switch over; the other's card asks the person about its checkout.
    const waits = boardTask({
      taskId: 'a1',
      title: 'Fix the login',
      phase: 'running',
      waitsForCheckout: { why: 'changes', repository: 'app', overwrites: ['README.md'] },
    })
    const asks = boardTask({ taskId: 'a2', title: 'Retry', phase: 'waiting' })
    const card = { id: 'c2', kind: 'checkout', taskId: 'a2' } as BoardCall
    const board: BoardSnapshot = { ...boardOf([waits, asks]), calls: [card] }
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board },
    })
    act(() => result.current.asides.clear(['a1', 'a2']))
    // Pressed: off the pills, held Up next, and the card that asked is gone with it, in the same frame.
    expect(result.current.pills).toEqual([])
    const over = result.current.moves.over as BoardSnapshot
    expect(over.calls).toEqual([])
    const lanes = lanesOf(over)
    expect(lanes.next.map((task) => task.taskId)).toEqual(['a1', 'a2'])
    expect(lanes.next.map((task) => task.phase)).toEqual(['held', 'held'])
    expect(lanes.next.every((task) => task.waitsForCheckout == null)).toBe(true)
    expect(lanes.paused).toBe(0)
    expect(lanes.calls).toEqual([])
    expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: 'a1' })
    // The board says so: held and off Scratch, the board's again.
    await act(async () => rerender({ board: boardOf([waits, asks].map((task) => ({ ...task, scratch: false, phase: 'held' as const }))) }))
    expect(result.current.moves.moving.size).toBe(0)
    expect(lanesOf(result.current.moves.over as BoardSnapshot).next.map((task) => task.taskId)).toEqual(['a1', 'a2'])
    expect(result.current.moves.failed).toBeNull()
  })

  it('makes one a task at once: it is on the board as work, off the pills, and the pane is the coordinator’s', () => {
    const { client } = fakeClient()
    const { result } = renderHook(() => useScreen(client, { board: boardOf([said]), lead: LEAD }))
    act(() => result.current.asides.pick('a1'))
    act(() => result.current.asides.makeTask('a1'))
    expect(client.shelveTask).toHaveBeenCalledWith({ taskId: 'a1', shelf: null })
    expect(result.current.pills).toEqual([])
    expect(result.current.asides.open.kind).toBe('coordinator')
    expect(result.current.moves.over?.tasks.find((task) => task.taskId === 'a1')).not.toHaveProperty('scratch')
  })

  // The board lists one waiting on the person under Needs you, not on Scratch, so the moves can't look for it there alone.
  it.each(['waiting', 'running', 'ready'] as const)('makes one a task and opens it, and clears one, while it is %s', (phase) => {
    for (const move of ['task', 'clear'] as const) {
      const { client } = fakeClient()
      const onTask = vi.fn()
      const { result } = renderHook(() => {
        const moves = useAsideMoves(client, boardOf([{ ...said, phase }]), 'p1')
        const [cache] = useState(makeQueryClient)
        const tasks = moves.over?.tasks ?? []
        return useAsides({
          client,
          cache,
          projectId: 'p1',
          lead: LEAD,
          scratch: phase === 'waiting' ? [] : tasks.filter((task) => task.scratch === true),
          tasks,
          moves,
          onTask,
          onTaskRefused: vi.fn(),
        })
      })
      act(() => result.current.pick('a1'))
      expect(result.current.open.kind).toBe('aside')
      act(() => (move === 'task' ? result.current.makeTask('a1') : result.current.clear(['a1'])))
      expect(result.current.open.kind).toBe('coordinator')
      if (move === 'task') {
        expect(client.shelveTask).toHaveBeenCalledWith({ taskId: 'a1', shelf: null })
        expect(onTask).toHaveBeenCalledWith('th-a1')
      } else expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: 'a1' })
    }
  })

  it('makes the open one a task though the board’s read no longer has it', () => {
    const { client } = fakeClient()
    const onTask = vi.fn()
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD, onTask }), {
      initialProps: { board: boardOf([said]) },
    })
    act(() => result.current.asides.pick('a1'))
    rerender({ board: boardOf([], 2) })
    act(() => result.current.asides.makeTask('a1'))
    expect(client.shelveTask).toHaveBeenCalledWith({ taskId: 'a1', shelf: null })
    expect(onTask).toHaveBeenCalledWith('th-a1')
  })

  it('refused, goes back from the task to the aside, with why, unless another is open since', async () => {
    const { client } = fakeClient({
      shelveTask: vi.fn(async () => {
        throw new ApiError({ reason: 'conflict', message: 'Still starting' })
      }),
    })
    const onTaskRefused = vi.fn()
    const { result } = renderHook(() => useScreen(client, { board: boardOf([said]), lead: LEAD, onTaskRefused }))
    act(() => result.current.asides.pick('a1'))
    act(() => result.current.asides.makeTask('a1'))
    expect(result.current.asides.open.kind).toBe('coordinator')
    await waitFor(() => expect(onTaskRefused).toHaveBeenCalledWith('th-a1'))
    expect(result.current.asides.open).toEqual({ kind: 'aside', taskId: 'a1', threadId: 'th-a1' })
    expect(result.current.moves.failed).toBe('Couldn’t make “Hi” a task. Still starting')
  })

  it.each(['clear', 'task'] as const)(
    'moves the open one that waits on the person at once (%s), though the board has it under Needs you rather than on Scratch',
    (move) => {
      const { client } = fakeClient()
      const waiting = { ...said, phase: 'waiting' as const }
      const { result } = renderHook(() => useScreen(client, { board: boardOf([waiting]), lead: LEAD }))
      act(() => result.current.asides.pick('a1'))
      expect(result.current.scratch).toEqual([])
      expect(result.current.pills.map((pill) => pill.id)).toEqual(['a1'])
      expect(result.current.asides.movable).toBe(true)
      act(() => (move === 'clear' ? result.current.asides.clear(['a1']) : result.current.asides.makeTask('a1')))
      if (move === 'clear') expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: 'a1' })
      else expect(client.shelveTask).toHaveBeenCalledWith({ taskId: 'a1', shelf: null })
      expect(result.current.pills).toEqual([])
      expect(result.current.asides.open.kind).toBe('coordinator')
    },
  )

  it('offers Make it a task on the one just sent only once the board has it, so its press always puts a card there', async () => {
    const { client } = fakeClient({ startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([]) },
    })
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => void (await result.current.asides.say('Hi')))
    // Open, its thread read, before the board has read it: its pill shows, and nothing of it is there to move yet.
    expect(result.current.asides.open).toMatchObject({ kind: 'aside', taskId: id })
    expect(result.current.asides.movable).toBe(false)
    rerender({ board: boardOf([boardTask({ taskId: id, title: 'Hi', phase: 'running' })]) })
    expect(result.current.asides.movable).toBe(true)
    act(() => result.current.asides.makeTask(id))
    expect(client.shelveTask).toHaveBeenCalledWith({ taskId: id, shelf: null })
    expect(result.current.moves.over?.tasks.find((task) => task.taskId === id)).not.toHaveProperty('scratch')
  })

  it('never brings back a blank pill for the one just sent, once it is cleared or made a task', async () => {
    const { client } = fakeClient({ startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([]) },
    })
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => void (await result.current.asides.say('Hi')))
    // Sent, before the board has its first exchange: its one pill, first.
    rerender({ board: boardOf([boardTask({ taskId: id, title: 'Hi', phase: 'running' })]) })
    expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
    act(() => result.current.asides.clear([id]))
    expect(result.current.pills).toEqual([])
    // Settled, and later gone from the board's read altogether: no pill comes back for it, titled or blank.
    rerender({ board: boardOf([boardTask({ taskId: id, title: 'Hi', phase: 'settled' })]) })
    rerender({ board: boardOf([]) })
    expect(result.current.pills).toEqual([])
    expect(result.current.asides.first).toBeNull()
  })

  it('never brings back a pill for one sent and answered, cleared or made a task, whatever the board reads after', async () => {
    const { client } = fakeClient({ startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([]) },
    })
    const answered = async (move: (id: string) => void, after: BoardTask['phase']) => {
      act(() => result.current.asides.begin(null))
      const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
      await act(async () => void (await result.current.asides.say('Hi')))
      // Its lead answered: the board has its first exchange.
      const task = boardTask({ taskId: id, title: 'Hi', phase: 'ready', latest: { at: ago(0), by: 'lead', said: 'Hello.' } })
      rerender({ board: boardOf([task]) })
      expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
      act(() => move(id))
      expect(result.current.pills).toEqual([])
      // The board catches up, then reads without it, as a board with only work does: no pill, titled or blank.
      rerender({ board: boardOf([{ ...task, phase: after, scratch: after === 'settled' }]) })
      rerender({ board: boardOf([]) })
      expect(result.current.pills).toEqual([])
      expect(result.current.asides.first).toBeNull()
    }
    await answered((id) => result.current.asides.clear([id]), 'settled')
    await answered((id) => result.current.asides.makeTask(id), 'ready')
  })
})

describe('an aside’s first words', () => {
  it('reuses an unsaid aside and changes or drops its quote without starting another', async () => {
    const unsaid = boardTask({ taskId: 'a1', title: '', unsaid: true })
    const { client } = fakeClient()
    const { result } = renderHook(() => useScreen(client, { board: boardOf([unsaid]), lead: LEAD }))
    await act(async () => expect(await result.current.asides.say('Hi')).toBe(false))
    act(() => result.current.asides.begin('The client retries.'))
    expect(result.current.asides.open).toEqual({ kind: 'new', taskId: 'a1', threadId: 'th-a1', quote: 'The client retries.' })
    act(() => result.current.asides.begin('Twice.'))
    expect(result.current.asides.open).toHaveProperty('quote', 'Twice.')
    act(() => result.current.asides.pick('a1'))
    expect(result.current.asides.open).toHaveProperty('quote', 'Twice.')
    act(() => result.current.asides.dropQuote())
    expect(result.current.asides.open).toHaveProperty('quote', null)
    await act(async () => expect(await result.current.asides.say('  \n ')).toBe(false))
    expect(client.startTask).not.toHaveBeenCalled()
    act(() => result.current.asides.clear(['a1']))
    expect(result.current.asides.open.kind).toBe('coordinator')
    expect(client.markTaskDone).not.toHaveBeenCalled()
    act(() => result.current.asides.begin('The client retries.'))
    await act(async () => expect(await result.current.asides.say('Why?')).toBe(true))
    expect(client.send).toHaveBeenCalledWith({ threadId: 'th-a1', body: '> The client retries.\n\nWhy?', disposition: 'after_current' })
    act(() => result.current.asides.pick(null))
    act(() => result.current.asides.dropQuote())
    act(() => result.current.asides.choose(LEAD))
    expect(result.current.asides.open.kind).toBe('coordinator')
    act(() => result.current.asides.pick('missing'))
    act(() => result.current.asides.makeTask('missing'))
    expect(client.shelveTask).not.toHaveBeenCalled()
  })

  it('starts again with the first words after its background start failed, and reports a failed retry', async () => {
    const startTask = vi
      .fn<Client['startTask']>()
      .mockRejectedValueOnce(new Error('Offline'))
      .mockRejectedValueOnce(new Error('Still offline'))
      .mockResolvedValueOnce({ id: 'a2', threadId: 'th-a2' } as never)
    const { client } = fakeClient({ startTask })
    const { result } = renderHook(() => useScreen(client, { board: boardOf([]), lead: LEAD }))
    act(() => result.current.asides.begin('Quoted'))
    await act(async () => {
      await expect(result.current.asides.say('Why?')).rejects.toThrow('Still offline')
    })
    expect(result.current.asides.items).toEqual([])
    await act(async () => expect(await result.current.asides.say('Why?')).toBe(true))
    expect(startTask).toHaveBeenLastCalledWith({
      projectId: 'p1',
      title: 'Why?',
      description: '> Quoted\n\nWhy?',
      steps: [LEAD],
      chat: true,
    })
    expect(result.current.asides.open).toEqual({ kind: 'aside', taskId: 'a2', threadId: 'th-a2' })
    expect(client.send).not.toHaveBeenCalled()
  })

  it('sends once while held and leaves a conversation the person opened meanwhile on screen', async () => {
    const { promise, resolve } = Promise.withResolvers<void>()
    const { client } = fakeClient({
      startTask: vi.fn(async () => ({ id: 'new', threadId: 'th-new' }) as never),
      send: vi.fn(() => promise),
    })
    const { result } = renderHook(() => useScreen(client, { board: boardOf([boardTask({ taskId: 'a1', title: 'Old' })]), lead: LEAD }))
    act(() => result.current.asides.begin(null))
    let sent: Promise<boolean> | undefined
    act(() => {
      sent = result.current.asides.say('Hi')
    })
    await act(async () => expect(await result.current.asides.say('Hi')).toBe(false))
    await waitFor(() => expect(client.send).toHaveBeenCalledOnce())
    act(() => result.current.asides.pick('a1'))
    await act(async () => {
      resolve()
      await sent
    })
    expect(result.current.asides.open).toEqual({ kind: 'aside', taskId: 'a1', threadId: 'th-a1' })
    expect(client.send).toHaveBeenCalledOnce()
  })

  it('keeps a delivered message when renaming or refreshing fails, without sending it again', async () => {
    const { client } = fakeClient({
      startTask: vi.fn(async () => ({ id: 'new', threadId: 'th-new' }) as never),
      renameTask: vi.fn(async () => {
        throw new Error('Rename refused')
      }),
    })
    const { result } = renderHook(() => useScreen(client, { board: boardOf([]), lead: LEAD }))
    await act(async () => result.current.asides.begin(null))
    await waitFor(() => expect(result.current.cache.getQueryData(['thread', 'th-new'])).toBeDefined())
    vi.mocked(client.getThread).mockRejectedValue(new Error('Refresh offline'))
    await act(async () => expect(await result.current.asides.say('Hi')).toBe(true))
    expect(client.send).toHaveBeenCalledOnce()
    expect(result.current.asides.open.kind).toBe('aside')
    expect(result.current.cache.getQueryData<import('@althar/contracts').ThreadSnapshot>(['thread', 'th-new'])?.items).toEqual(
      expect.arrayContaining([expect.objectContaining({ kind: 'user_message', content: expect.objectContaining({ text: 'Hi' }) })]),
    )
  })

  it('restores a failed move to the board, without undoing another aside’s successful clear', async () => {
    const one = boardTask({ taskId: 'a1', title: '' })
    const two = boardTask({ taskId: 'a2', title: 'Keep' })
    const { client } = fakeClient({
      shelveTask: vi.fn(async () => {
        throw new ApiError({ reason: 'conflict', message: 'Still starting' })
      }),
      markTaskDone: vi.fn(async ({ taskId: id }) => {
        if (id === 'a1') throw new ApiError({ reason: 'conflict', message: 'Still starting' })
      }),
    })
    const { result } = renderHook(() => useScreen(client, { board: boardOf([one, two]), lead: LEAD }))
    act(() => result.current.asides.makeTask('a1'))
    await waitFor(() => expect(result.current.moves.failed).toBe('Couldn’t make the aside a task. Still starting'))
    expect(result.current.scratch.map((task) => task.taskId)).toEqual(['a1', 'a2'])
    act(() => result.current.asides.clear(['a1', 'a2']))
    await waitFor(() => expect(result.current.moves.failed).toBe('Couldn’t clear the aside. Still starting'))
    expect(result.current.scratch.map((task) => task.taskId)).toEqual(['a1'])
  })

  it('shows the words and title while startup is held, and opens a cached thread without a loading gap', async () => {
    let started!: (value: never) => void
    const { client } = fakeClient({
      startTask: vi.fn(
        () =>
          new Promise<never>((resolve) => {
            started = resolve
          }),
      ),
    })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([]) },
    })
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    let sent!: Promise<boolean>
    act(() => {
      sent = result.current.asides.say('Hi')
    })
    expect(result.current.pills).toEqual([{ id, title: 'Hi' }])
    expect(result.current.asides.items).toMatchObject([{ kind: 'user_message', content: { text: 'Hi' } }])
    // A board read made before the first words never blanks its title.
    rerender({ board: boardOf([boardTask({ taskId: id, title: '', unsaid: true })]) })
    expect(result.current.pills).toEqual([{ id, title: 'Hi' }])
    await act(async () => {
      started({ id, threadId: 'th-new' } as never)
      await sent
    })
    expect(result.current.asides.open).toEqual({ kind: 'aside', taskId: id, threadId: 'th-new' })
    expect(result.current.cache.getQueryData(['thread', 'th-new'])).toBeDefined()
  })

  it('clears one whose first words went from here though the board still reads it unsaid: gone at once, and for good', async () => {
    const { client } = fakeClient({ startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-new' }) as never) })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([]) },
    })
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => {
      await result.current.asides.say('Which file holds the retry?')
    })
    // The board's read from before its first words landed: unsaid, as it was made by +.
    rerender({ board: boardOf([boardTask({ taskId: id, title: '', phase: 'running', unsaid: true })], 2) })
    expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
    act(() => result.current.asides.clear([id]))
    // Its words were said, so its × clears it: it goes, the runtime is told, and no later frame brings it back (#941).
    expect(result.current.pills).toEqual([])
    expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: id })
    rerender({ board: boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'running' })], 3) })
    expect(result.current.pills).toEqual([])
  })

  it('clears one whose first words went from here before the board has it at all: gone at once, and for good', async () => {
    const { client } = fakeClient({ startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-new' }) as never) })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([]) },
    })
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => {
      await result.current.asides.say('Which file holds the retry?')
    })
    // Its pill is drawn ahead of the board, which has no row of it yet.
    expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
    act(() => result.current.asides.clear([id]))
    expect(result.current.pills).toEqual([])
    expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: id })
    // The board's first read of it, from before the clear, and the next one: neither brings it back (#941).
    rerender({ board: boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'running' })], 2) })
    expect(result.current.pills).toEqual([])
    rerender({ board: boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'settled' })], 3) })
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
  })

  it('clears one whose first words are still on their way: gone at once, the runtime told only once it has them', async () => {
    const model = Promise.withResolvers<void>()
    const { client } = fakeClient({
      startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never),
      setModel: vi.fn(() => model.promise),
    })
    const { result, rerender } = renderHook(
      (props: { board: BoardSnapshot; lead: PlanStep }) => useScreen(client, { board: props.board, lead: props.lead }),
      { initialProps: { board: boardOf([]), lead: LEAD } },
    )
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    // Another model picked after +: it is set on its thread before the words go, and the × is pressed meanwhile.
    rerender({
      board: boardOf([boardTask({ taskId: id, title: '', phase: 'running', unsaid: true })], 2),
      lead: { ...LEAD, model: 'sonnet' },
    })
    let said!: Promise<boolean>
    act(() => {
      said = result.current.asides.say('Which file holds the retry?')
    })
    await waitFor(() => expect(client.setModel).toHaveBeenCalled())
    act(() => result.current.asides.clear([id]))
    expect(result.current.pills).toEqual([])
    expect(client.markTaskDone).not.toHaveBeenCalled()
    await act(async () => {
      model.resolve()
      await said
    })
    // Its words first, then the clear: the runtime never takes them for new work after it settled (#941).
    await waitFor(() => expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: id }))
    expect(vi.mocked(client.send).mock.invocationCallOrder[0]).toBeLessThan(vi.mocked(client.markTaskDone).mock.invocationCallOrder[0]!)
    rerender({ board: boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'running' })], 3), lead: LEAD })
    expect(result.current.pills).toEqual([])
  })

  it('carries a clear to the aside started again with the first words, which never opens', async () => {
    const retry = Promise.withResolvers<never>()
    const startTask = vi.fn<Client['startTask']>().mockRejectedValueOnce(new Error('Offline')).mockReturnValueOnce(retry.promise)
    const { client } = fakeClient({ startTask })
    const { result, rerender } = renderHook((props: { board: BoardSnapshot }) => useScreen(client, { ...props, lead: LEAD }), {
      initialProps: { board: boardOf([]) },
    })
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    // It couldn't start at +, so its first words start it again; the × is pressed while that start is on its way.
    let said!: Promise<boolean>
    act(() => {
      said = result.current.asides.say('Which file holds the retry?')
    })
    await waitFor(() => expect(startTask).toHaveBeenCalledTimes(2))
    act(() => result.current.asides.clear([id]))
    expect(result.current.pills).toEqual([])
    expect(result.current.asides.open).toEqual({ kind: 'coordinator' })
    await act(async () => {
      retry.resolve({ id: 'a2', threadId: 'th-a2' } as never)
      await said
    })
    // The words went with the new one, so it is the one cleared, and the coordinator stays open (#941).
    await waitFor(() => expect(client.markTaskDone).toHaveBeenCalledWith({ taskId: 'a2' }))
    expect(client.markTaskDone).not.toHaveBeenCalledWith({ taskId: id })
    expect(result.current.asides.open).toEqual({ kind: 'coordinator' })
    rerender({ board: boardOf([boardTask({ taskId: 'a2', title: 'Which file holds the retry?', phase: 'running' })], 2) })
    expect(result.current.pills).toEqual([])
    rerender({ board: boardOf([boardTask({ taskId: 'a2', title: 'Which file holds the retry?', phase: 'settled' })], 3) })
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
  })

  it('only closes one cleared while its first words were on their way, where they never went', async () => {
    const { client } = fakeClient({
      startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never),
      setModel: vi.fn(async () => {
        throw new Error('Offline')
      }),
    })
    const { result, rerender } = renderHook(
      (props: { board: BoardSnapshot; lead: PlanStep }) => useScreen(client, { board: props.board, lead: props.lead }),
      { initialProps: { board: boardOf([]), lead: LEAD } },
    )
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    rerender({
      board: boardOf([boardTask({ taskId: id, title: '', phase: 'running', unsaid: true })], 2),
      lead: { ...LEAD, model: 'sonnet' },
    })
    let said!: Promise<boolean>
    act(() => {
      said = result.current.asides.say('Which file holds the retry?')
    })
    act(() => result.current.asides.clear([id]))
    await act(async () => {
      await expect(said).rejects.toThrow('Offline')
    })
    // Nothing was said in it, so there is nothing to clear: it waits, unsaid and off the pills, for the next +.
    expect(client.send).not.toHaveBeenCalled()
    expect(client.markTaskDone).not.toHaveBeenCalled()
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
    // The board's own read hides it, no move of the window's: it is on no lane of work, only Scratch, which shows it unsaid.
    await waitFor(() => expect(result.current.moves.moving.size).toBe(0))
    const lanes = lanesOf(result.current.moves.over as BoardSnapshot)
    expect(lanes.scratch.map((task) => task.taskId)).toEqual([id])
    expect([...lanes.next, ...lanes.running, ...lanes.waiting.map((one) => one.task)].map((task) => task.taskId)).not.toContain(id)
    expect(result.current.pills).toEqual([])
    // And the next + opens it again, rather than starting another.
    act(() => result.current.asides.begin(null))
    expect(result.current.asides.open).toMatchObject({ kind: 'new', taskId: id })
    expect(client.startTask).toHaveBeenCalledTimes(1)
  })

  it('returns failed first words to the composer, removes their optimistic copy, and can send again', async () => {
    const { client } = fakeClient({
      startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-new' }) as never),
      send: vi.fn(async () => {
        throw new Error('Claude Code is signed out.')
      }),
    })
    const { result } = renderHook(() => useScreen(client, { board: boardOf([]), lead: LEAD }))
    act(() => result.current.asides.begin(null))
    await act(async () => {
      await expect(result.current.asides.say('Hi')).rejects.toThrow('Claude Code is signed out.')
    })
    expect(result.current.asides.open.kind).toBe('new')
    expect(result.current.asides.items).toEqual([])
    expect(
      result.current.cache
        .getQueryData<import('@althar/contracts').ThreadSnapshot>(['thread', 'th-new'])
        ?.items.some((item) => item.id.startsWith('sending:')),
    ).toBe(false)
    vi.mocked(client.send).mockResolvedValueOnce(undefined)
    await act(async () => {
      expect(await result.current.asides.say('Hi')).toBe(true)
    })
  })

  it('go on the lead picked as they are sent: another agent takes the thread, another model or effort is set first', async () => {
    const { client } = fakeClient({ startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result, rerender } = renderHook((props: { lead: PlanStep }) => useScreen(client, { board: boardOf([]), lead: props.lead }), {
      initialProps: { lead: LEAD },
    })
    // The same lead as at +: its words go to the lead that got ready.
    act(() => result.current.asides.begin(null))
    await act(async () => void (await result.current.asides.say('Hi')))
    expect(client.send).toHaveBeenCalledWith({ threadId: 'th-n1', body: 'Hi', disposition: 'after_current' })
    expect(client.switchAgent).not.toHaveBeenCalled()

    // Another model and effort picked after +: set on its thread, then the words.
    act(() => result.current.asides.begin(null))
    rerender({ lead: { ...LEAD, model: 'sonnet', effort: 'low' } })
    await act(async () => void (await result.current.asides.say('And this?')))
    expect(client.setModel).toHaveBeenCalledWith({ threadId: 'th-n1', model: 'sonnet' })
    expect(client.setEffort).toHaveBeenCalledWith({ threadId: 'th-n1', effort: 'low' })
    expect(client.switchAgent).not.toHaveBeenCalled()

    // Another agent picked after +: it takes the thread, with the words.
    act(() => result.current.asides.begin(null))
    rerender({ lead: { ...LEAD, agentId: 'codex', model: 'gpt', effort: null } })
    await act(async () => void (await result.current.asides.say('Codex, then')))
    expect(client.switchAgent).toHaveBeenCalledWith({ threadId: 'th-n1', agentId: 'codex', model: 'gpt', body: 'Codex, then' })
  })

  it('go on what its own picker shows, picked after +, while the coordinator’s pick is left as it was', async () => {
    const { client } = fakeClient({ startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result } = renderHook(() => useScreen(client, { board: boardOf([]), lead: LEAD }))
    // Nothing new open: no lead of its own, so the composer's picker is the coordinator's.
    expect(result.current.asides.lead).toBeNull()
    act(() => result.current.asides.begin(null))
    expect(client.startTask).toHaveBeenCalledWith(expect.objectContaining({ steps: [LEAD] }))
    expect(result.current.asides.lead).toEqual(LEAD)
    // Another effort, then another agent, in its picker: it shows the last, and its words go on it.
    act(() => result.current.asides.choose({ ...LEAD, effort: 'low' }))
    expect(result.current.asides.lead).toEqual({ ...LEAD, effort: 'low' })
    const codex: PlanStep = { key: 'implement', agentId: 'codex', model: 'gpt', effort: null, skipped: false }
    act(() => result.current.asides.choose(codex))
    expect(result.current.asides.lead).toEqual(codex)
    await act(async () => void (await result.current.asides.say('Hi')))
    expect(client.switchAgent).toHaveBeenCalledWith({ threadId: 'th-n1', agentId: 'codex', model: 'gpt', body: 'Hi' })
    expect(client.send).not.toHaveBeenCalled()
    // Said, it is an aside, with a composer of its own: the picker is the coordinator's again, on its own lead.
    expect(result.current.asides.lead).toBeNull()
    // The next + starts on the coordinator's pick, not the last aside's.
    act(() => result.current.asides.begin(null))
    expect(result.current.asides.lead).toEqual(LEAD)
  })
})
