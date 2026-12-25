import { act, renderHook, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type BoardCall, type BoardSnapshot, type BoardTask, isAside, type PlanStep } from '@althar/contracts'

import { useStoredBoard } from '../../../../src/renderer/data/boards'
import { type Client, messageOf } from '../../../../src/renderer/data/client'
import { useServices } from '../../../../src/renderer/data/Services'
import { lanesOf } from '../../../../src/renderer/features/board/lanes'
import { asidesOf, asideWords, useAsideMoves, useAsides, withOpenAside } from '../../../../src/renderer/features/project/Asides'
import { asideTitle } from '../../../../src/renderer/shared/tasks/asideTitle'
import { changed, fakeClient } from '../../../fixtures'
import { providing, servicesFor, storeSettled } from '../../../render'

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

interface ScreenProps {
  readonly lead: PlanStep
  readonly onTask?: (threadId: string) => void
  readonly onTaskRefused?: (threadId: string) => void
}

/** The pane's asides as the project's screen has them: the board as the window's store shows it, the person's moves held over it. */
const useScreen = (props: ScreenProps) => {
  const { client, cache } = useServices()
  const { board } = useStoredBoard('p1')
  const moves = useAsideMoves(board)
  const tasks = board?.tasks ?? []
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
    board,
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

/**
 * The pane over a project's board as the window's store holds it, its tasks as the runtime has them (`read`), which the store
 * reads as a change says so; shown once the store has read it.
 */
const screenOf = async (board: BoardSnapshot, calls: Partial<Client> = {}, props: Partial<ScreenProps> = {}) => {
  let now = board
  const { client, emit, cursor } = fakeClient({ getBoard: vi.fn(async () => now), ...calls })
  const services = servicesFor(client)
  /** Waits out what the store reads again after the changes emitted. */
  const settle = () => storeSettled(services, cursor(), { projectId: 'p1' })
  const view = renderHook((given: ScreenProps) => useScreen(given), {
    wrapper: providing(services),
    initialProps: { lead: LEAD, ...props },
  })
  await waitFor(() => expect(view.result.current.board).not.toBeNull())
  /** The runtime has the board so, and says each card it had or has changed, naming the command that did it where one did. */
  const read = async (next: BoardSnapshot, command?: string) => {
    const ids = new Set([...now.tasks, ...next.tasks].map((task) => task.taskId))
    now = next
    for (const id of ids) act(() => emit({ ...changed('card', id, `th-${id}`), ...(command === undefined ? {} : { command }) }))
    await settle()
  }
  /** The command a move was sent under: the latest, or that many presses in. */
  const commandOf = (call: 'markTaskDone' | 'shelveTask', at = -1) => {
    const [sent] = vi.mocked(client[call]).mock.calls.at(at) ?? []
    return (sent as { commandId: string }).commandId
  }
  return { client, ...view, read, commandOf, settle }
}

const pressed = { commandId: expect.any(String) }

describe('moves on asides', () => {
  const said = boardTask({ taskId: 'a1', title: 'Hi', phase: 'ready', latest: { at: ago(0), by: 'lead', said: 'Hello.' } })

  it.each(['clear', 'task'] as const)(
    'keeps a %s from the press through a read from before it, until what it caused arrives, then shows the board’s',
    async (move) => {
      const view = await screenOf(boardOf([said]))
      act(() => (move === 'clear' ? view.result.current.asides.clear(['a1']) : view.result.current.asides.makeTask('a1')))
      expect(view.result.current.pills).toEqual([])
      // A read of the board from before the runtime took it: its pill stays gone.
      await view.read(boardOf([said]))
      expect(view.result.current.pills).toEqual([])
      const agreed = move === 'clear' ? { ...said, phase: 'settled' as const } : { ...said, scratch: false }
      await view.read(boardOf([agreed]), view.commandOf(move === 'clear' ? 'markTaskDone' : 'shelveTask'))
      await waitFor(() => expect(view.result.current.moves.moving.size).toBe(0))
      expect(view.result.current.pills).toEqual([])
      // A real later reopening is still the board's to show.
      await view.read(boardOf([said]))
      await waitFor(() => expect(view.result.current.pills.map((pill) => pill.id)).toEqual(['a1']))
    },
  )

  it('clears one at once, keeps it gone until the board says so, and brings it back with why where the runtime refused', async () => {
    let refuse = false
    const view = await screenOf(boardOf([said]), {
      markTaskDone: vi.fn(async () => {
        if (refuse) throw new ApiError({ reason: 'conflict', message: 'Althar is still starting it.' })
      }),
    })
    const { result } = view
    act(() => result.current.asides.pick('a1'))
    expect(result.current.asides.open.kind).toBe('aside')
    // Pressed: its pill goes, and the pane is the coordinator's, in the same frame.
    act(() => result.current.asides.clear(['a1']))
    expect(result.current.pills).toEqual([])
    expect(result.current.asides.open.kind).toBe('coordinator')
    expect(view.client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: 'a1' })
    // A read of the board from before the runtime took it still has it on Scratch: it stays gone.
    await view.read(boardOf([said]))
    expect(result.current.pills).toEqual([])
    // The board says it settled: the board's again.
    await view.read(boardOf([{ ...said, phase: 'settled' }]), view.commandOf('markTaskDone'))
    await waitFor(() => expect(result.current.moves.moving.size).toBe(0))
    expect(result.current.pills).toEqual([])

    // Refused, it comes back, and the line says why.
    const other = boardTask({ taskId: 'a2', title: 'Retry', latest: { at: ago(0), by: 'lead', said: 'Twice.' } })
    await view.read(boardOf([other]))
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

  it('brings one back with why where the runtime took the clear and something of it is still open', async () => {
    const retry = boardTask({ taskId: 'a2', title: 'Retry', state: 'open', latest: { at: ago(0), by: 'lead', said: 'Twice.' } })
    const view = await screenOf(boardOf([retry]))
    act(() => view.result.current.asides.clear(['a2']))
    expect(view.result.current.pills).toEqual([])
    // What the clear caused arrives: its task still open, on Scratch.
    await view.read(boardOf([retry]), view.commandOf('markTaskDone'))
    await waitFor(() => expect(view.result.current.moves.failed).toBe('Couldn’t clear “Retry”. Something of it is still open.'))
    expect(view.result.current.pills.map((pill) => pill.id)).toEqual(['a2'])
  })

  it('keeps one cleared whose card the workspace worked out as it settled, its lead not yet stopped, until it reads settled', async () => {
    const retry = boardTask({ taskId: 'a2', title: 'Retry', state: 'open', phase: 'running' })
    const view = await screenOf(boardOf([retry]))
    act(() => view.result.current.asides.clear(['a2']))
    // Its card as the board worked it out as it settled: at work, though the task is done. Nothing says it failed, and it
    // stays gone.
    await view.read(boardOf([{ ...retry, state: 'done', settledAt: '2026-11-11T11:30:00.000Z' }]), view.commandOf('markTaskDone'))
    expect(view.result.current.moves.failed).toBeNull()
    expect(view.result.current.pills).toEqual([])
    expect(view.result.current.moves.moving.size).toBe(1)
    // Worked out again once its lead stopped: settled, the board's again.
    await view.read(boardOf([{ ...retry, state: 'done', phase: 'settled' }]))
    await waitFor(() => expect(view.result.current.moves.moving.size).toBe(0))
    expect(view.result.current.pills).toEqual([])
    expect(view.result.current.moves.failed).toBeNull()
  })

  it('leaves two cleared whose changes arrive the other way round: neither comes back, and no line says so', async () => {
    const two = [said, boardTask({ taskId: 'a2', title: 'Retry', latest: { at: ago(0), by: 'lead', said: 'Twice.' } })]
    const view = await screenOf(boardOf(two))
    act(() => view.result.current.asides.clear(['a1']))
    act(() => view.result.current.asides.clear(['a2']))
    expect(view.result.current.pills).toEqual([])
    const settled = boardOf(two.map((task) => ({ ...task, phase: 'settled' as const })))
    await view.read(settled, view.commandOf('markTaskDone', 1))
    expect(view.result.current.pills).toEqual([])
    await view.read(settled, view.commandOf('markTaskDone', 0))
    await waitFor(() => expect(view.result.current.moves.moving.size).toBe(0))
    expect(view.result.current.pills).toEqual([])
    expect(view.result.current.moves.failed).toBeNull()
  })

  it('holds one cleared before it began, waiting for its checkout, at once: Up next, its card gone, as the runtime holds it', async () => {
    // One waits for a file git won't switch over; the other's card asks the person about its checkout.
    const waits = boardTask({
      taskId: 'a1',
      title: 'Fix the login',
      phase: 'running',
      waitsForCheckout: { why: 'changes', repository: 'app', overwrites: ['README.md'] },
    })
    const asks = boardTask({ taskId: 'a2', title: 'Retry', phase: 'waiting' })
    const card = { id: 'c2', kind: 'checkout', taskId: 'a2' } as BoardCall
    const view = await screenOf({ ...boardOf([waits, asks]), calls: [card] })
    await waitFor(() => expect(view.result.current.board?.calls).toHaveLength(1))
    act(() => view.result.current.asides.clear(['a1', 'a2']))
    // Pressed: off the pills, held Up next, and the card that asked is gone with it, in the same frame.
    expect(view.result.current.pills).toEqual([])
    const over = view.result.current.board as BoardSnapshot
    expect(over.calls).toEqual([])
    const lanes = lanesOf(over)
    expect(lanes.next.map((task) => task.taskId).toSorted()).toEqual(['a1', 'a2'])
    expect(lanes.next.map((task) => task.phase)).toEqual(['held', 'held'])
    expect(lanes.next.every((task) => task.waitsForCheckout == null)).toBe(true)
    expect(lanes.paused).toBe(0)
    expect(lanes.calls).toEqual([])
    expect(view.client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: 'a1' })
    // The board says so: held and off Scratch, the board's again.
    const held = boardOf([waits, asks].map((task) => ({ ...task, scratch: false, phase: 'held' as const })))
    await view.read(held, view.commandOf('markTaskDone', 0))
    await view.read(held, view.commandOf('markTaskDone', 1))
    await waitFor(() => expect(view.result.current.moves.moving.size).toBe(0))
    expect(
      lanesOf(view.result.current.board as BoardSnapshot)
        .next.map((task) => task.taskId)
        .toSorted(),
    ).toEqual(['a1', 'a2'])
    expect(view.result.current.moves.failed).toBeNull()
  })

  it('makes one a task at once: it is on the board as work, off the pills, and the pane is the coordinator’s', async () => {
    const view = await screenOf(boardOf([said]))
    act(() => view.result.current.asides.pick('a1'))
    act(() => view.result.current.asides.makeTask('a1'))
    expect(view.client.shelveTask).toHaveBeenCalledWith({ ...pressed, taskId: 'a1', shelf: null })
    expect(view.result.current.pills).toEqual([])
    expect(view.result.current.asides.open.kind).toBe('coordinator')
    expect(view.result.current.board?.tasks.find((task) => task.taskId === 'a1')).not.toHaveProperty('scratch')
  })

  it('brings one made a task back with why where its answer was lost and the workspace never made it', async () => {
    const onTaskRefused = vi.fn()
    const view = await screenOf(
      boardOf([said]),
      {
        shelveTask: vi.fn(async () => {
          throw new Error('The connection closed.')
        }),
      },
      { onTaskRefused },
    )
    act(() => view.result.current.asides.pick('a1'))
    act(() => view.result.current.asides.makeTask('a1'))
    // Lost on the way: held, for all the window knows it went, until the workspace says.
    await view.settle()
    expect(view.result.current.pills).toEqual([])
    expect(view.result.current.moves.failed).toBeNull()
    // The workspace never made it: its card, said as the change the store read again, is still on Scratch.
    await view.read(boardOf([said]), view.commandOf('shelveTask'))
    await waitFor(() =>
      expect(view.result.current.moves.failed).toBe(`Couldn’t make “Hi” a task. ${messageOf(new Error('The connection closed.'))}`),
    )
    expect(onTaskRefused).toHaveBeenCalledWith('th-a1')
  })

  // The board lists one waiting on the person under Needs you, not on Scratch, so the moves can't look for it there alone.
  it.each(['waiting', 'running', 'ready'] as const)('makes one a task and opens it, and clears one, while it is %s', async (phase) => {
    for (const move of ['task', 'clear'] as const) {
      const onTask = vi.fn()
      const { result, client } = await screenOf(boardOf([{ ...said, phase }]), {}, { onTask })
      act(() => result.current.asides.pick('a1'))
      expect(result.current.asides.open.kind).toBe('aside')
      act(() => (move === 'task' ? result.current.asides.makeTask('a1') : result.current.asides.clear(['a1'])))
      expect(result.current.asides.open.kind).toBe('coordinator')
      if (move === 'task') {
        expect(client.shelveTask).toHaveBeenCalledWith({ ...pressed, taskId: 'a1', shelf: null })
        expect(onTask).toHaveBeenCalledWith('th-a1')
      } else expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: 'a1' })
    }
  })

  it('makes the open one a task though the board’s read no longer has it', async () => {
    const onTask = vi.fn()
    const view = await screenOf(boardOf([said]), {}, { onTask })
    act(() => view.result.current.asides.pick('a1'))
    await view.read(boardOf([], 2))
    act(() => view.result.current.asides.makeTask('a1'))
    expect(view.client.shelveTask).toHaveBeenCalledWith({ ...pressed, taskId: 'a1', shelf: null })
    expect(onTask).toHaveBeenCalledWith('th-a1')
  })

  it('refused, goes back from the task to the aside, with why, unless another is open since', async () => {
    const onTaskRefused = vi.fn()
    const { result } = await screenOf(
      boardOf([said]),
      {
        shelveTask: vi.fn(async () => {
          throw new ApiError({ reason: 'conflict', message: 'Still starting' })
        }),
      },
      { onTaskRefused },
    )
    act(() => result.current.asides.pick('a1'))
    act(() => result.current.asides.makeTask('a1'))
    expect(result.current.asides.open.kind).toBe('coordinator')
    await waitFor(() => expect(onTaskRefused).toHaveBeenCalledWith('th-a1'))
    expect(result.current.asides.open).toEqual({ kind: 'aside', taskId: 'a1', threadId: 'th-a1' })
    expect(result.current.moves.failed).toBe('Couldn’t make “Hi” a task. Still starting')
  })

  it.each(['clear', 'task'] as const)(
    'moves the open one that waits on the person at once (%s), though the board has it under Needs you rather than on Scratch',
    async (move) => {
      const waiting = { ...said, phase: 'waiting' as const }
      const { result, client } = await screenOf(boardOf([waiting]))
      act(() => result.current.asides.pick('a1'))
      expect(result.current.scratch).toEqual([])
      expect(result.current.pills.map((pill) => pill.id)).toEqual(['a1'])
      expect(result.current.asides.movable).toBe(true)
      act(() => (move === 'clear' ? result.current.asides.clear(['a1']) : result.current.asides.makeTask('a1')))
      if (move === 'clear') expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: 'a1' })
      else expect(client.shelveTask).toHaveBeenCalledWith({ ...pressed, taskId: 'a1', shelf: null })
      expect(result.current.pills).toEqual([])
      expect(result.current.asides.open.kind).toBe('coordinator')
    },
  )

  it('offers Make it a task on the one just sent only once the board has it, so its press always puts a card there', async () => {
    const view = await screenOf(boardOf([]), { startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result } = view
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => void (await result.current.asides.say('Hi')))
    // Open, its thread read, before the board has read it: its pill shows, and nothing of it is there to move yet.
    expect(result.current.asides.open).toMatchObject({ kind: 'aside', taskId: id })
    expect(result.current.asides.movable).toBe(false)
    await view.read(boardOf([boardTask({ taskId: id, title: 'Hi', phase: 'running' })]))
    await waitFor(() => expect(result.current.asides.movable).toBe(true))
    act(() => result.current.asides.makeTask(id))
    expect(view.client.shelveTask).toHaveBeenCalledWith({ ...pressed, taskId: id, shelf: null })
    expect(result.current.board?.tasks.find((task) => task.taskId === id)).not.toHaveProperty('scratch')
  })

  it('never brings back a blank pill for the one just sent, once it is cleared or made a task', async () => {
    const view = await screenOf(boardOf([]), { startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result } = view
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => void (await result.current.asides.say('Hi')))
    // Sent, before the board has its first exchange: its one pill, first.
    await view.read(boardOf([boardTask({ taskId: id, title: 'Hi', phase: 'running' })]))
    expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
    act(() => result.current.asides.clear([id]))
    expect(result.current.pills).toEqual([])
    // Settled, and later gone from the board's read altogether: no pill comes back for it, titled or blank.
    await view.read(boardOf([boardTask({ taskId: id, title: 'Hi', phase: 'settled' })]), view.commandOf('markTaskDone'))
    await view.read(boardOf([]))
    expect(result.current.pills).toEqual([])
    expect(result.current.asides.first).toBeNull()
  })

  it('never brings back a pill for one sent and answered, cleared or made a task, whatever the board reads after', async () => {
    const view = await screenOf(boardOf([]), { startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
    const { result } = view
    const answered = async (move: (id: string) => void, call: 'markTaskDone' | 'shelveTask', after: BoardTask['phase']) => {
      act(() => result.current.asides.begin(null))
      const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
      await act(async () => void (await result.current.asides.say('Hi')))
      // Its lead answered: the board has its first exchange.
      const task = boardTask({ taskId: id, title: 'Hi', phase: 'ready', latest: { at: ago(0), by: 'lead', said: 'Hello.' } })
      await view.read(boardOf([task]))
      expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
      act(() => move(id))
      expect(result.current.pills).toEqual([])
      // The board catches up, then reads without it, as a board with only work does: no pill, titled or blank.
      await view.read(boardOf([{ ...task, phase: after, scratch: after === 'settled' }]), view.commandOf(call))
      await view.read(boardOf([]))
      expect(result.current.pills).toEqual([])
      expect(result.current.asides.first).toBeNull()
    }
    await answered((id) => result.current.asides.clear([id]), 'markTaskDone', 'settled')
    await answered((id) => result.current.asides.makeTask(id), 'shelveTask', 'ready')
  })
})

describe('an aside’s first words', () => {
  it('reuses an unsaid aside and changes or drops its quote without starting another', async () => {
    const unsaid = boardTask({ taskId: 'a1', title: '', unsaid: true })
    const { client, result } = await screenOf(boardOf([unsaid]))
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
    const { client, result } = await screenOf(boardOf([]), { startTask })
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
    const { client, result } = await screenOf(boardOf([boardTask({ taskId: 'a1', title: 'Old' })]), {
      startTask: vi.fn(async () => ({ id: 'new', threadId: 'th-new' }) as never),
      send: vi.fn(() => promise),
    })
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
    const { client, result } = await screenOf(boardOf([]), {
      startTask: vi.fn(async () => ({ id: 'new', threadId: 'th-new' }) as never),
      renameTask: vi.fn(async () => {
        throw new Error('Rename refused')
      }),
    })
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
    const { result } = await screenOf(boardOf([one, two]), {
      shelveTask: vi.fn(async () => {
        throw new ApiError({ reason: 'conflict', message: 'Still starting' })
      }),
      markTaskDone: vi.fn(async ({ taskId: id }) => {
        if (id === 'a1') throw new ApiError({ reason: 'conflict', message: 'Still starting' })
      }),
    })
    act(() => result.current.asides.makeTask('a1'))
    await waitFor(() => expect(result.current.moves.failed).toBe('Couldn’t make the aside a task. Still starting'))
    expect(result.current.scratch.map((task) => task.taskId)).toEqual(['a1', 'a2'])
    act(() => result.current.asides.clear(['a1', 'a2']))
    await waitFor(() => expect(result.current.moves.failed).toBe('Couldn’t clear the aside. Still starting'))
    expect(result.current.scratch.map((task) => task.taskId)).toEqual(['a1'])
  })

  it('shows the words and title while startup is held, and opens a cached thread without a loading gap', async () => {
    let started!: (value: never) => void
    const view = await screenOf(boardOf([]), {
      startTask: vi.fn(
        () =>
          new Promise<never>((resolve) => {
            started = resolve
          }),
      ),
    })
    const { result } = view
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    let sent!: Promise<boolean>
    act(() => {
      sent = result.current.asides.say('Hi')
    })
    expect(result.current.pills).toEqual([{ id, title: 'Hi' }])
    expect(result.current.asides.items).toMatchObject([{ kind: 'user_message', content: { text: 'Hi' } }])
    // A board read made before the first words never blanks its title.
    await view.read(boardOf([boardTask({ taskId: id, title: '', unsaid: true })]))
    expect(result.current.pills).toEqual([{ id, title: 'Hi' }])
    await act(async () => {
      started({ id, threadId: 'th-new' } as never)
      await sent
    })
    expect(result.current.asides.open).toEqual({ kind: 'aside', taskId: id, threadId: 'th-new' })
    expect(result.current.cache.getQueryData(['thread', 'th-new'])).toBeDefined()
  })

  it('clears one whose first words went from here though the board still reads it unsaid: gone at once, and for good', async () => {
    const view = await screenOf(boardOf([]), { startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-new' }) as never) })
    const { client, result } = view
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => {
      await result.current.asides.say('Which file holds the retry?')
    })
    // The board's read from before its first words landed: unsaid, as it was made by +.
    await view.read(boardOf([boardTask({ taskId: id, title: '', phase: 'running', unsaid: true })]))
    expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
    act(() => result.current.asides.clear([id]))
    // Its words were said, so its × clears it: it goes, the runtime is told, and no later read brings it back (#941).
    expect(result.current.pills).toEqual([])
    expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: id })
    await view.read(boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'running' })]))
    expect(result.current.pills).toEqual([])
    await view.read(
      boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'settled' })]),
      view.commandOf('markTaskDone'),
    )
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
  })

  it('clears one whose first words went from here before the board has it at all: gone at once, and for good', async () => {
    const view = await screenOf(boardOf([]), { startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-new' }) as never) })
    const { client, result } = view
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await act(async () => {
      await result.current.asides.say('Which file holds the retry?')
    })
    // Its pill is drawn ahead of the board, which has no row of it yet.
    expect(result.current.pills.map((pill) => pill.id)).toEqual([id])
    act(() => result.current.asides.clear([id]))
    expect(result.current.pills).toEqual([])
    expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: id })
    // The board's first read of it, from before the clear, and the one the clear caused: neither brings it back (#941).
    await view.read(boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'running' })]))
    expect(result.current.pills).toEqual([])
    await view.read(
      boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'settled' })]),
      view.commandOf('markTaskDone'),
    )
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
  })

  it('clears one whose first words are still on their way: gone at once, the runtime told only once it has them', async () => {
    const model = Promise.withResolvers<void>()
    const view = await screenOf(boardOf([]), {
      startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never),
      setModel: vi.fn(() => model.promise),
    })
    const { client, result } = view
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    // Another model picked after +: it is set on its thread before the words go, and the × is pressed meanwhile.
    await view.read(boardOf([boardTask({ taskId: id, title: '', phase: 'running', unsaid: true })]))
    view.rerender({ lead: { ...LEAD, model: 'sonnet' } })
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
    await waitFor(() => expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: id }))
    expect(vi.mocked(client.send).mock.invocationCallOrder[0]).toBeLessThan(vi.mocked(client.markTaskDone).mock.invocationCallOrder[0]!)
    await view.read(boardOf([boardTask({ taskId: id, title: 'Which file holds the retry?', phase: 'running' })]))
    expect(result.current.pills).toEqual([])
  })

  it('carries a clear to the aside started again with the first words, which never opens', async () => {
    const retry = Promise.withResolvers<never>()
    const startTask = vi.fn<Client['startTask']>().mockRejectedValueOnce(new Error('Offline')).mockReturnValueOnce(retry.promise)
    const view = await screenOf(boardOf([]), { startTask })
    const { client, result } = view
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
    await waitFor(() => expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: 'a2' }))
    expect(client.markTaskDone).not.toHaveBeenCalledWith(expect.objectContaining({ taskId: id }))
    expect(result.current.asides.open).toEqual({ kind: 'coordinator' })
    await view.read(boardOf([boardTask({ taskId: 'a2', title: 'Which file holds the retry?', phase: 'running' })]))
    expect(result.current.pills).toEqual([])
    await view.read(
      boardOf([boardTask({ taskId: 'a2', title: 'Which file holds the retry?', phase: 'settled' })]),
      view.commandOf('markTaskDone'),
    )
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
  })

  it.each(['before', 'after'] as const)(
    'carries a clear pressed %s it is started again to the one its words and files go to, once they have',
    async (when) => {
      const retry = Promise.withResolvers<never>()
      const sends = Promise.withResolvers<never>()
      const startTask = vi.fn<Client['startTask']>().mockRejectedValueOnce(new Error('Offline')).mockReturnValueOnce(retry.promise)
      const view = await screenOf(boardOf([]), { startTask, send: vi.fn(() => sends.promise) })
      const { client, result } = view
      act(() => result.current.asides.begin(null))
      const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
      // It couldn't start at +, and a start can't carry a file: it is started again, and the words go to it after.
      let said!: Promise<boolean>
      act(() => {
        said = result.current.asides.say('Read this', {
          outgoing: { sent: [], pictures: [], files: [{ grant: 'g1' }], attached: [] },
        })
      })
      await waitFor(() => expect(startTask).toHaveBeenCalledTimes(2))
      if (when === 'before') act(() => result.current.asides.clear([id]))
      await act(async () => retry.resolve({ id: 'a2', threadId: 'th-a2' } as never))
      await waitFor(() => expect(client.send).toHaveBeenCalled())
      if (when === 'after') act(() => result.current.asides.clear(['a2']))
      expect(result.current.pills).toEqual([])
      expect(result.current.asides.open).toEqual({ kind: 'coordinator' })
      expect(client.markTaskDone).not.toHaveBeenCalled()
      await act(async () => {
        sends.resolve(undefined as never)
        await said
      })
      // Its words first, then the clear, of the one they went to (#941).
      await waitFor(() => expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: 'a2' }))
      expect(client.markTaskDone).toHaveBeenCalledTimes(1)
      expect(result.current.asides.open).toEqual({ kind: 'coordinator' })
      await view.read(boardOf([boardTask({ taskId: 'a2', title: 'Read this', phase: 'running' })]))
      expect(result.current.pills).toEqual([])
    },
  )

  it('clears one cleared while its first words were on their way, where they never went, as the × said', async () => {
    const view = await screenOf(boardOf([]), {
      startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never),
      setModel: vi.fn(async () => {
        throw new Error('Offline')
      }),
    })
    const { client, result } = view
    act(() => result.current.asides.begin(null))
    const id = result.current.asides.open.kind === 'new' ? result.current.asides.open.taskId : ''
    await view.read(boardOf([boardTask({ taskId: id, title: '', phase: 'running', unsaid: true })]))
    view.rerender({ lead: { ...LEAD, model: 'sonnet' } })
    let said!: Promise<boolean>
    act(() => {
      said = result.current.asides.say('Which file holds the retry?')
    })
    act(() => result.current.asides.clear([id]))
    await act(async () => {
      await expect(said).rejects.toThrow('Offline')
    })
    // Its words never went, so nothing waits on them: it is cleared as the person pressed, and stays gone.
    expect(client.send).not.toHaveBeenCalled()
    await waitFor(() => expect(client.markTaskDone).toHaveBeenCalledWith({ ...pressed, taskId: id }))
    expect(result.current.pills).toEqual([])
    await view.read(boardOf([boardTask({ taskId: id, title: '', phase: 'settled', unsaid: true })]), view.commandOf('markTaskDone'))
    await waitFor(() => expect(result.current.moves.moving.size).toBe(0))
    expect(result.current.pills).toEqual([])
    expect(result.current.moves.failed).toBeNull()
  })

  it('returns failed first words to the composer, removes their optimistic copy, and can send again', async () => {
    const { client, result } = await screenOf(boardOf([]), {
      startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-new' }) as never),
      send: vi.fn(async () => {
        throw new Error('Claude Code is signed out.')
      }),
    })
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
    const { client, result, rerender } = await screenOf(boardOf([]), {
      startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never),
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
    const { client, result } = await screenOf(boardOf([]), { startTask: vi.fn(async () => ({ id: 'n1', threadId: 'th-n1' }) as never) })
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
  it('leave the person where they went, where one that couldn’t start starts again with its words', async () => {
    const other = boardTask({ taskId: 'a1', title: 'Hi', phase: 'ready', latest: { at: ago(0), by: 'lead', said: 'Hello.' } })
    let start: (task: never) => void = () => undefined
    const startTask = vi
      .fn()
      .mockRejectedValueOnce(new ApiError({ reason: 'conflict', message: 'Codex is signed out.' }))
      .mockImplementationOnce(() => new Promise((resolve) => (start = resolve)))
    const { result } = await screenOf(boardOf([other]), { startTask })
    await act(async () => result.current.asides.begin(null))
    let went: Promise<unknown> = Promise.resolve()
    await act(async () => void (went = result.current.asides.say('Which file?')))
    await waitFor(() => expect(startTask).toHaveBeenCalledTimes(2))
    act(() => result.current.asides.pick('a1'))
    await act(async () => {
      start({ id: 'n1', threadId: 'th-n1' } as never)
      await went
    })
    expect(result.current.asides.open).toMatchObject({ kind: 'aside', taskId: 'a1' })
  })
})
