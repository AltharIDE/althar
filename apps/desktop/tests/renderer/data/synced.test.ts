import { describe, expect, it, vi } from 'vitest'

import type { Edit, KeptObject } from '@althar/client-store'
import { boardTask, makeFakeWorkspace } from '@althar/client-store/testing'
import { ApiError, refusedAs } from '@althar/contracts'

import { boardSnapshotOf, heldError, homeOf, namedIn, UNREADABLE } from '../../../src/renderer/data/boards'
import { caughtUp, settledCard, startSyncNow } from '../../../src/renderer/data/synced'

/*
 * The window's store over a workspace (data/synced.ts, docs/plans/sync.md 2.4): a project's board, Home and a thread as the
 * store holds them, current as each change arrives with what it moved, and a press shown over them from the press until
 * what it caused arrives, whatever the call answers: refused, it goes at once; answered, or lost on the way, it stays
 * until the workspace says, and the old value never shows between.
 */

const started = () => {
  const fake = makeFakeWorkspace()
  const projectId = fake.addProject('Kestrel')
  const synced = startSyncNow(fake.workspace)
  return { fake, projectId, synced }
}

/** A press that renames a task's card, shown so from the press. */
const renaming = (id: string, title: string): Edit => ({
  kind: 'card',
  id,
  to: (synced: KeptObject | undefined) =>
    synced?.kind === 'card' && synced.task !== null ? { ...synced, task: { ...synced.task, title } } : null,
})

/** A project's board as its screen draws it, held; and each title a task showed, in order, from the moment it was held. */
const boardOf = (synced: ReturnType<typeof started>['synced'], projectId: string, taskId?: string) => {
  void synced.hold({ of: 'open', projectId })
  void synced.hold({ of: 'settled', projectId })
  const view = synced.screens.board(projectId)
  const board = () => boardSnapshotOf(view.getSnapshot())
  const titleOf = () => board()?.tasks.find((task) => task.taskId === taskId)?.title
  const titles: Array<string | undefined> = []
  view.subscribe(() => {
    const now = titleOf()
    if (now !== titles.at(-1)) titles.push(now)
  })
  return { board, titleOf, titles }
}

describe('the board in the window’s store', () => {
  it('shows nothing before its first read, then its cards, each moved as its change arrives', async () => {
    const { fake, projectId, synced } = started()
    const taskId = fake.addTask(projectId, 'Fix the login')
    const { board } = boardOf(synced, projectId)
    expect(board()).toBeNull()
    await vi.waitFor(() => expect(board()?.tasks.map((task) => task.title)).toEqual(['Fix the login']))
    fake.rename(taskId, 'Fix the sign-in')
    fake.deliver()
    await vi.waitFor(() => expect(board()?.tasks.map((task) => task.title)).toEqual(['Fix the sign-in']))
    // Settled, it is among the board's settled cards, after the open.
    const other = fake.addTask(projectId, 'Retry twice')
    fake.settle(taskId)
    fake.deliver()
    await vi.waitFor(() =>
      expect(board()?.tasks.map((task) => [task.taskId, task.settledAt !== null])).toEqual([
        [other, false],
        [taskId, true],
      ]),
    )
    await synced.stop()
  })

  it('says why it doesn’t show: the workspace’s refusal, what it answered that can’t be read, or the project gone', () => {
    const failed = { read: false, whole: false, stale: false, failed: true, missing: false }
    const refused = new ApiError({ reason: 'Refused', message: 'The workspace is busy.' })
    expect(heldError(failed, 'project', refused)).toBe('The workspace is busy.')
    // Answered, so with no refusal: never that the runtime didn't answer.
    expect(heldError(failed, 'project', undefined)).toBe(UNREADABLE)
    expect(heldError({ ...failed, failed: false, missing: true }, 'project', undefined)).toMatch(/project/)
    // Read before, it shows as it was while it is asked again.
    expect(heldError({ ...failed, read: true }, 'project', undefined)).toBeNull()
  })
})

describe('the other tasks a card names', () => {
  // As the workspace sends them (cardObject): another task by id alone, its own holder's line whole.
  const at = '2026-12-18T00:00:00.000Z'
  const holder = (taskId: string, title: string, threadId: string | null) => ({
    taskId,
    title,
    threadId,
    kept: false,
    running: [{ id: 'dev', command: 'bun dev', url: null, startedAt: at, ended: null }],
  })
  const blank = (taskId: string) => ({ taskId, title: '', threadId: null, kept: false, running: [] })
  const login = {
    ...boardTask({ id: 'login', threadId: 'thread-login', title: 'Fix the login', createdAt: at }),
    queued: { busy: 1, atOnce: 1, holders: [holder('login', 'Fix the login', 'thread-login')] },
  }
  const dark = {
    ...boardTask({ id: 'dark', threadId: 'thread-dark', title: 'Dark mode', createdAt: at }),
    waitsForCheckout: { why: 'taken' as const, by: { taskId: 'login', title: '' } },
    queued: { busy: 1, atOnce: 1, holders: [blank('login')] },
  }
  const named = { why: 'taken', by: { taskId: 'login', title: 'Fix the login' } }

  it('are named from their own cards: the checkout’s holder and the places’ holders', () => {
    const [first, second] = namedIn([login, dark])
    expect(first).toBe(login)
    expect(second?.waitsForCheckout).toEqual(named)
    expect(second?.queued?.holders).toEqual([holder('login', 'Fix the login', 'thread-login')])
  })

  it('stay as they came where their card isn’t held, and a task naming none is the same task', () => {
    const [only] = namedIn([dark])
    expect(only).toBe(dark)
    const changes = { ...dark, waitsForCheckout: { why: 'changes' as const, repository: 'kestrel' }, queued: null }
    expect(namedIn([login, changes])[1]).toBe(changes)
  })

  it('are named on the board and on Home alike', () => {
    const card = (task: typeof login) => ({
      kind: 'card' as const,
      id: task.taskId,
      projectId: 'p',
      at: 1,
      task,
      calls: [],
      onHome: true,
      settled: false,
      turnsAt: null,
    })
    const held = { read: true, whole: true, stale: false, failed: false, missing: false }
    const open = [card(login), card(dark)]
    const board = boardSnapshotOf({ own: undefined, open, settled: [], openHeld: held, settledHeld: held, settledTotal: 0 })
    expect(board?.tasks[1]?.waitsForCheckout).toEqual(named)
    expect(homeOf({ cards: open, calls: [], held })?.tasks[1]?.waitsForCheckout).toEqual(named)
  })
})

describe('Home in the window’s store', () => {
  it('shows each listed project’s open cards, once the projects and theirs are read, and a card that settles goes', async () => {
    const { fake, projectId, synced } = started()
    const second = fake.addProject('Heron')
    const one = fake.addTask(projectId, 'Fix the login')
    const two = fake.addTask(second, 'Retry twice')
    void synced.hold({ of: 'projects' })
    for (const id of [projectId, second]) void synced.hold({ of: 'open', projectId: id })
    const home = () => homeOf(synced.screens.home().getSnapshot())
    await vi.waitFor(() =>
      expect(home()?.tasks.map((task) => [task.taskId, task.projectId])).toEqual([
        [one, projectId],
        [two, second],
      ]),
    )
    fake.settle(one)
    fake.deliver()
    await vi.waitFor(() => expect(home()?.tasks.map((task) => task.taskId)).toEqual([two]))
    await synced.stop()
  })
})

describe('a thread in the window’s store', () => {
  it('holds its items in order, each said as it arrives, and none of another thread', async () => {
    const { fake, projectId, synced } = started()
    const threadId = fake.threadOf(fake.addTask(projectId, 'Fix the login'))
    const elsewhere = fake.threadOf(fake.addTask(projectId, 'Retry twice'))
    const first = fake.say(threadId, 'Which file?')
    fake.say(elsewhere, 'Not this one')
    void synced.hold({ of: 'items', threadId })
    const thread = () => synced.screens.thread(threadId).getSnapshot()
    await vi.waitFor(() => expect(thread().items.map((item) => item.id)).toEqual([first]))
    const second = fake.say(threadId, 'The client’s.')
    fake.edit(first, 'Which file holds it?')
    fake.deliver()
    await vi.waitFor(() => expect(thread().items.map((item) => item.id)).toEqual([first, second]))
    const edited = thread().items[0]
    expect(edited?.kind === 'user_message' ? edited.content.text : undefined).toBe('Which file holds it?')
    await synced.stop()
  })
})

describe('a place the window opens on', () => {
  it('waits for what it shows only where the store has never read it: one kept from before opens at once', async () => {
    const { fake, projectId, synced } = started()
    const threadId = fake.threadOf(fake.addTask(projectId, 'Fix the login'))
    fake.say(threadId, 'Which file?')
    fake.pauseReads()
    let opened = false
    const first = synced.opening({ of: 'items', threadId }).then(() => (opened = true))
    await vi.waitFor(() => expect(fake.readsHeld()).toBe(1))
    expect(opened).toBe(false)
    fake.resumeReads()
    await first
    // Kept since: opened again, it shows what it kept, and is caught up behind the screen.
    fake.say(threadId, 'The client’s.')
    fake.pauseReads()
    await synced.opening({ of: 'items', threadId })
    expect(synced.screens.thread(threadId).getSnapshot().items).toHaveLength(1)
    fake.resumeReads()
    await synced.stop()
  })
})

describe('what is read beside the window’s store', () => {
  it('waits for the store to stand as far on as it was read, and its items with it', async () => {
    const { fake, projectId, synced } = started()
    const threadId = fake.threadOf(fake.addTask(projectId, 'Fix the login'))
    fake.say(threadId, 'Which file?')
    await synced.hold({ of: 'items', threadId })
    const view = synced.screens.thread(threadId)
    // A head read after the next change: the store hasn't heard it yet.
    const said = fake.say(threadId, 'The client’s.')
    let caught = false
    const waiting = caughtUp(synced, view, { cursor: fake.cursor() }).then(() => (caught = true))
    await Promise.resolve()
    expect(caught).toBe(false)
    fake.deliver()
    await waiting
    expect(view.getSnapshot().items.map((item) => item.id)).toContain(said)
    await synced.stop()
  })

  it('gives up as the screen leaves, and after a while all the same', async () => {
    const { fake, projectId, synced } = started()
    const threadId = fake.threadOf(fake.addTask(projectId, 'Fix the login'))
    await synced.hold({ of: 'items', threadId })
    const view = synced.screens.thread(threadId)
    const leaving = new AbortController()
    const left = caughtUp(synced, view, { cursor: fake.cursor() + 1, signal: leaving.signal })
    leaving.abort()
    await left
    vi.useFakeTimers()
    try {
      let caught = false
      const waiting = caughtUp(synced, view, { cursor: fake.cursor() + 1 }).then(() => (caught = true))
      await vi.advanceTimersByTimeAsync(1_000)
      expect(caught).toBe(false)
      await vi.advanceTimersByTimeAsync(1_000)
      await waiting
    } finally {
      vi.useRealTimers()
    }
    await synced.stop()
  })
})

describe('a press on the window’s store', () => {
  it('shows from the press, through a change from before it, until the change it caused arrives', async () => {
    const { fake, projectId, synced } = started()
    const taskId = fake.addTask(projectId, 'old')
    const shown = boardOf(synced, projectId, taskId)
    await vi.waitFor(() => expect(shown.titleOf()).toBe('old'))
    let answer = () => {}
    const going = synced.press(
      { commandId: 'c1', edits: [renaming(taskId, 'new')] },
      () => new Promise<void>((resolve) => (answer = resolve)),
    )
    expect(shown.titleOf()).toBe('new')
    // Its agent moves it meanwhile, by a change of its own: the press shows over it.
    fake.rename(taskId, 'old, by its agent')
    fake.deliver()
    await vi.waitFor(() => expect(fake.drained()).toBe(true))
    expect(shown.titleOf()).toBe('new')
    answer()
    await going
    expect(synced.screens.pressesHeld().getSnapshot().has('c1')).toBe(true)
    // What it caused arrives: the workspace's card from then on, and nothing between.
    fake.rename(taskId, 'new', { command: 'c1' })
    fake.deliver()
    expect((await settledCard(synced, 'c1', taskId))?.task?.title).toBe('new')
    expect(shown.titles).toEqual(['old', 'new'])
    await synced.stop()
  })

  it('refused by the workspace, goes at once, and fails with the call’s own error', async () => {
    const { fake, projectId, synced } = started()
    const taskId = fake.addTask(projectId, 'old')
    const shown = boardOf(synced, projectId, taskId)
    await vi.waitFor(() => expect(shown.titleOf()).toBe('old'))
    const refused = new ApiError({
      reason: 'TaskRefused',
      message: 'Its pull request is open.',
      code: { _tag: 'TaskRefused', why: 'pull_open' },
    })
    const going = synced.press({ commandId: 'c1', edits: [renaming(taskId, 'new')] }, () => Promise.reject(refused))
    expect(shown.titleOf()).toBe('new')
    const failed = await going.then(
      () => undefined,
      (failure: unknown) => failure,
    )
    expect(failed).toBe(refused)
    expect(refusedAs(failed, 'TaskRefused', 'pull_open')).toBe(true)
    expect(shown.titleOf()).toBe('old')
    expect(synced.screens.pressesHeld().getSnapshot().has('c1')).toBe(false)
    expect(shown.titles).toEqual(['old', 'new', 'old'])
    await synced.stop()
  })

  it('lost on the way, stays shown until the workspace says it ran, and fails with why it was lost', async () => {
    const { fake, projectId, synced } = started()
    const taskId = fake.addTask(projectId, 'old')
    const shown = boardOf(synced, projectId, taskId)
    await vi.waitFor(() => expect(shown.titleOf()).toBe('old'))
    const lost = new Error('The connection closed.')
    const failed = await synced
      .press({ commandId: 'c1', edits: [renaming(taskId, 'new')] }, () => Promise.reject(lost))
      .then(
        () => undefined,
        (failure: unknown) => failure,
      )
    expect(failed).toBe(lost)
    // For all the window knows it went: shown as pressed, held.
    expect(shown.titleOf()).toBe('new')
    expect(synced.screens.pressesHeld().getSnapshot().has('c1')).toBe(true)
    fake.rename(taskId, 'new', { command: 'c1' })
    fake.deliver()
    expect((await settledCard(synced, 'c1', taskId))?.task?.title).toBe('new')
    expect(shown.titles).toEqual(['old', 'new'])
    await synced.stop()
  })
})
