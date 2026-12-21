import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { BoardCall, BoardSnapshot, BoardTask, CanvasSummary, ThreadItem } from '@althar/contracts'

import { boardSnapshotOf } from '../../../../src/renderer/data/boards'
import { lanesOf } from '../../../../src/renderer/features/board/lanes'
import { askToOpen, takeAsked } from '../../../../src/renderer/features/canvases/opening'
import { blocksOf } from '../../../../src/renderer/shared/thread/thread'
import { card, fakeClient, items, NOW } from '../../../fixtures'
import { servicesFor } from '../../../render'

/*
 * An artifact where it shows (ADR-104): in the thread that started it, as a
 * picture read live, its earlier items folding as a later version arrives;
 * and its own chat on the board, in Running while it works and in Needs you
 * while it asks, answered there, on no lane otherwise and never an aside.
 */

const navigated = vi.hoisted(() => ({ to: [] as Array<unknown> }))
vi.mock('@tanstack/react-router', async (original) => ({
  ...(await original<typeof import('@tanstack/react-router')>()),
  useNavigate: () => (to: unknown) => void navigated.to.push(to),
}))

const { ThreadBlocks } = await import('../../../../src/renderer/shared/thread/ThreadBlocks')
const { BoardView } = await import('../../../../src/renderer/features/board/BoardView')
const { ServicesProvider } = await import('../../../../src/renderer/data/Services')
const { render } = await import('@testing-library/react')

const PROJECT = `proj_${'b2'.repeat(16)}`
const CHAT = `task_${'c3'.repeat(16)}`
const CHAT_THREAD = `thr_${'d4'.repeat(16)}`
const CANVAS = `cnv_${'e5'.repeat(16)}`
const TITLE = 'App Store and Play screenshots'

const boardTask = (over: Partial<BoardTask>): BoardTask =>
  ({ ...card({ plan: null }), state: 'open', createdAt: NOW, settledAt: null, changed: null, here: [], ...over }) as BoardTask

const chatOn = (phase: BoardTask['phase'], canvasId: string | null = CANVAS) =>
  boardTask({ taskId: CHAT, threadId: CHAT_THREAD, title: TITLE, phase, kind: 'plain', scratch: true, artifact: { canvasId } })

const question: BoardCall = {
  id: 'q_first',
  kind: 'question',
  title: 'Which direction first?',
  reason: '',
  command: null,
  stuck: null,
  createdAt: NOW,
  taskId: CHAT,
  threadId: CHAT_THREAD,
  taskTitle: TITLE,
  taskSlug: 'store-screenshots',
  question: {
    message: 'First',
    fields: [
      {
        id: 'first',
        question: 'Which direction should I write the headlines for first?',
        type: 'choice',
        options: [
          { value: 'a', label: 'A' },
          { value: 'b', label: 'B' },
        ],
        multiple: false,
        wordsField: 'first_words',
        required: false,
      },
    ],
  },
}

const board = (tasks: ReadonlyArray<BoardTask>, calls: ReadonlyArray<BoardCall> = []): BoardSnapshot => ({
  cursor: 3,
  tasks: [...tasks],
  calls: [...calls],
  settledTotal: 0,
})

const canvas = (number: number): CanvasSummary => ({
  id: CANVAS,
  projectId: PROJECT,
  name: 'store-screenshots',
  group: null,
  latest: {
    number,
    base: number === 1 ? null : number - 1,
    title: TITLE,
    kind: 'markdown',
    entry: 'README.md',
    manifest: `${number}`.repeat(64),
    entrySha256: 'e'.repeat(64),
    note: number === 1 ? 'Four directions' : 'Headlines written',
    files: 1,
    bytes: 120,
    by: { role: 'chat', taskId: CHAT, taskTitle: TITLE, threadId: CHAT_THREAD },
    at: NOW,
  },
  versions: number,
  openComments: 0,
  archived: false,
  chat: { taskId: CHAT, threadId: CHAT_THREAD },
})

describe('an artifact’s own chat on the board’s lanes', () => {
  it('is in Running while its chat works, the first version or the next, and never among the asides', () => {
    for (const canvasId of [null, CANVAS]) {
      const lanes = lanesOf(board([chatOn('running', canvasId)]))
      expect(lanes.running.map((one) => one.taskId)).toEqual([CHAT])
      expect(lanes.scratch).toEqual([])
    }
  })

  it('is in Needs you while it asks, its question held by it, counted once', () => {
    const lanes = lanesOf(board([chatOn('waiting')], [question]))
    expect(lanes.waiting.map(({ task, call }) => [task.taskId, call.id])).toEqual([[CHAT, 'q_first']])
    expect(lanes.calls).toEqual([])
  })

  it('is on no lane once its chat is done, nor among the asides, while an aside still is', () => {
    const aside = boardTask({
      taskId: 'task_aside',
      threadId: 'thr_aside',
      title: 'Why does it back off twice?',
      phase: 'ready',
      scratch: true,
    })
    const lanes = lanesOf(board([chatOn('ready'), aside]))
    expect(lanes.scratch.map((one) => one.taskId)).toEqual(['task_aside'])
    expect([...lanes.running, ...lanes.ready, ...lanes.waiting.map(({ task }) => task)].map((one) => one.taskId)).toEqual([])
  })
})

let sequence = 0
const artifactItem = (version: number | null): ThreadItem => {
  sequence += 1
  return {
    id: `artifact_${sequence}`,
    sequence,
    createdAt: NOW,
    agentId: 'claude-code',
    kind: 'artifact',
    content: { taskId: CHAT, threadId: CHAT_THREAD, projectId: PROJECT, title: TITLE, version },
  } as ThreadItem
}

const drawThread = (threadItems: ReadonlyArray<ThreadItem>, client: ReturnType<typeof fakeClient>['client']) => {
  const blocks = blocksOf({ items: threadItems, turnRunning: false, worktree: null }, new Map(), () => 'now')
  return render(
    <ServicesProvider value={servicesFor(client)}>
      <ThreadBlocks blocks={blocks} threadId="thc" />
    </ServicesProvider>,
  )
}

describe('an artifact in the thread that started it', () => {
  it('draws while its chat draws the first version, under what was said, and opens in its room', async () => {
    const { client } = fakeClient({
      getBoard: vi.fn(async () => board([chatOn('running', null)])),
      listCanvases: vi.fn(async () => []),
    })
    drawThread([items.tool({ title: 'start_artifact' }), artifactItem(null), items.says('I’ve started it.')], client)
    expect(await screen.findByText('Drawing')).toBeTruthy()
    const said = screen.getByText('I’ve started it.')
    const picture = screen.getByRole('button', { name: `Open ${TITLE}` })
    expect(said.compareDocumentPosition(picture) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Open' }))
    expect(takeAsked(PROJECT)).toBe(CHAT)
    expect(navigated.to.at(-1)).toMatchObject({ params: { projectId: PROJECT }, search: { room: 'artifacts' } })
  })

  it('stands in the turn that started it, under what it said, as the runtime posts it with the agent’s session', () => {
    const blocks = blocksOf(
      {
        items: [items.tool({ title: 'start_artifact' }), artifactItem(null), items.says('I’ve started it.')],
        turnRunning: false,
        worktree: null,
      },
      new Map(),
      () => 'now',
    )
    expect(blocks.map((block) => block.kind)).toEqual(['turn'])
    const [turn] = blocks
    expect(turn?.kind === 'turn' && turn.said.map((part) => part.kind)).toEqual(['message', 'artifact'])
  })

  it.each([
    ['stopped', 'Not drawn yet'],
    ['waiting', 'Asks you'],
  ] as const)('stands still, saying so, where its chat is %s before anything is drawn', async (phase, words) => {
    const { client } = fakeClient({
      getBoard: vi.fn(async () => board([chatOn(phase, null)])),
      listCanvases: vi.fn(async () => []),
    })
    drawThread([artifactItem(null)], client)
    expect(await screen.findByText(words)).toBeTruthy()
    expect(screen.queryByText('Drawing')).toBeNull()
  })

  it('shows its latest version once drawn, and folds as a later one arrives below, which says so', async () => {
    const { client } = fakeClient({
      getBoard: vi.fn(async () => board([])),
      listCanvases: vi.fn(async () => [canvas(2)]),
    })
    drawThread([artifactItem(null), items.says('Started.'), items.you('Thanks'), artifactItem(2)], client)
    expect(await screen.findByText('v2 below')).toBeTruthy()
    // The start item stood for v1, so it folds saying that one, never the later one twice.
    expect(screen.getByRole('button', { name: /v1$/ })).toBeTruthy()
    expect(screen.getByText('Its chat drew v2')).toBeTruthy()
    expect(screen.getByText('Headlines written')).toBeTruthy()
    askToOpen(PROJECT, 'nothing')
    takeAsked(PROJECT)
  })
})

describe('an artifact’s own chat on the board', () => {
  const view = (snapshot: BoardSnapshot, client: ReturnType<typeof fakeClient>['client']) => {
    // The board its store reads.
    vi.mocked(client.getBoard).mockImplementation(async () => snapshot)
    const services = servicesFor(client)
    return render(
      <ServicesProvider value={services}>
        <BoardView projectId={PROJECT} lanes={lanesOf(snapshot)} agents={[]} now={NOW} onOpen={vi.fn()} />
      </ServicesProvider>,
    )
  }

  it('is the board’s own card said to be an artifact before anything is drawn', async () => {
    const { client } = fakeClient({ listCanvases: vi.fn(async () => []) })
    view(board([chatOn('running', null)]), client)
    expect(await screen.findByText('Artifact')).toBeTruthy()
    expect(screen.getByText('Drawing')).toBeTruthy()
    expect(screen.getByText(TITLE)).toBeTruthy()
    // No time since it started beside the word, in any form `ago` says it (a minute, an hour, an older date).
    expect(screen.queryByText(/just now|\bago\b|\d+\s?[smhd]\b|\d{4}/)).toBeNull()
  })

  it('asks on its tile once drawn, answered there at once and sent to its chat', async () => {
    const answerQuestion = vi.fn(async () => undefined)
    const { client } = fakeClient({ listCanvases: vi.fn(async () => [canvas(1)]), answerQuestion })
    const snapshot = board([chatOn('waiting')], [question])
    vi.mocked(client.getBoard).mockImplementation(async () => snapshot)
    const services = servicesFor(client)
    // Its cards held in the store, as the board's screen holds them.
    await act(() => services.synced.hold({ of: 'open', projectId: PROJECT }))
    render(
      <ServicesProvider value={services}>
        <BoardView projectId={PROJECT} lanes={lanesOf(snapshot)} agents={[]} now={NOW} onOpen={vi.fn()} />
      </ServicesProvider>,
    )
    expect(await screen.findByText('Asks you')).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Answer B' }))
    expect(answerQuestion).toHaveBeenCalledWith({
      attentionId: 'q_first',
      answers: { first: { values: ['b'] } },
      commandId: expect.any(String),
    })
    // At once, before the runtime says: its chat at work, its call gone.
    const now = boardSnapshotOf(services.synced.screens.board(PROJECT).getSnapshot())
    expect(now?.tasks.find((one) => one.taskId === CHAT)?.phase).toBe('running')
    expect(now?.calls).toEqual([])
  })

  it('says so on its tile where the answer couldn’t go', async () => {
    const answerQuestion = vi.fn(async () => {
      throw new Error('The workspace is offline.')
    })
    const { client } = fakeClient({ listCanvases: vi.fn(async () => [canvas(1)]), answerQuestion })
    view(board([chatOn('waiting')], [question]), client)
    await userEvent.click(await screen.findByRole('button', { name: 'Answer A' }))
    await waitFor(() => expect(screen.getByText(/Your answer didn’t go/)).toBeTruthy())
  })

  const permission = (over: Partial<BoardCall>): BoardCall => ({
    ...question,
    id: 'p_ask',
    kind: 'permission',
    command: 'git grep x',
    question: undefined,
    ...over,
  })

  const viewOf = (snapshot: BoardSnapshot, listCanvases: () => Promise<CanvasSummary[]>) => {
    const { client } = fakeClient({ listCanvases: vi.fn(listCanvases) })
    // The board its store reads.
    vi.mocked(client.getBoard).mockImplementation(async () => snapshot)
    const services = servicesFor(client)
    return render(
      <ServicesProvider value={services}>
        <BoardView projectId={PROJECT} lanes={lanesOf(snapshot)} agents={[]} now={NOW} onOpen={vi.fn()} />
      </ServicesProvider>,
    )
  }

  it('says what a permission asks in a line, never the script nor a title that carries it, and opens its room when pressed', async () => {
    const script = 'for b in overview dock star; do cat > $b.html <<EOF\n<!doctype html>\nEOF\ndone'
    for (const title of [script, 'Run git grep x']) {
      const { container, unmount } = viewOf(
        board([chatOn('waiting', null)], [permission({ title, command: title === script ? script : 'git grep x' })]),
        async () => [],
      )
      expect(await screen.findByText('Wants to run a command')).toBeTruthy()
      expect(container.textContent).not.toContain('git grep')
      expect(container.textContent).not.toContain('cat >')
      // The compact card of a task's permission, with no preview to reserve.
      expect(container.querySelector('img')).toBeNull()
      await userEvent.click(screen.getByRole('button', { name: TITLE }))
      // Before its first version, by its chat's task.
      expect(takeAsked(PROJECT)).toBe(CHAT)
      expect(navigated.to.at(-1)).toMatchObject({ params: { projectId: PROJECT }, search: { room: 'artifacts' } })
      unmount()
    }
  })

  it('says what can’t be undone on a permission that can’t', async () => {
    const merge = permission({
      title: 'gh pr merge 635',
      command: 'gh pr merge 635',
      irreversible: {
        kind: 'publish',
        verb: 'Merge #635',
        done: 'Merged #635',
        stays: 'The merge stays.',
        through: { command: 'gh pr merge 635' },
      },
    })
    viewOf(board([chatOn('waiting')], [merge]), async () => [canvas(1)])
    // One line, whole on hover.
    expect((await screen.findByText('Merge #635. Can’t be undone.')).getAttribute('title')).toBe('Merge #635. Can’t be undone.')
  })

  it('keeps the command off the board for a permission set aside, its chat no longer waiting, and opens its room', async () => {
    const { container } = viewOf(board([chatOn('running')], [permission({ title: 'Run git grep x' })]), async () => [canvas(1)])
    expect(await screen.findByText('Wants to run a command')).toBeTruthy()
    expect(container.textContent).not.toContain('git grep')
    const asked = (await screen.findByText('Wants to run a command')).closest('article')
    await userEvent.click(within(asked as HTMLElement).getByRole('button', { name: TITLE }))
    expect(navigated.to.at(-1)).toMatchObject({ search: { room: 'artifacts' } })
  })

  it('works on in Running as its tile, with what is coming', async () => {
    const { client } = fakeClient({ listCanvases: vi.fn(async () => [canvas(1)]) })
    view(board([chatOn('running')]), client)
    expect(await screen.findByText('Drawing v2')).toBeTruthy()
  })
})
