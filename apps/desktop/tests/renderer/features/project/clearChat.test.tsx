import { act, renderHook, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { isMac } from '@althar/ui/foundations'
import { ApiError, type ConversationView, type CoordinatorSnapshot, PAGE, type ThreadItem } from '@althar/contracts'

import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { continued } from '../../../../src/renderer/data/reads'
import { useBoard } from '../../../../src/renderer/features/board/useBoard'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { ProjectView } from '../../../../src/renderer/features/project/ProjectView'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import { changed, coordinatorSnapshot, fakeClient, items, snapshot, streamed } from '../../../fixtures'
import { servicesFor, storeSettled, useSettingsOf, withServices } from '../../../render'

/*
 * Clearing the coordinator's chat from the project's conversation: /clear
 * asks the question on clearing the view; the
 * context ring's foot asks it on forgetting; the line where a cleared view
 * begins reads the earlier conversation or takes the clear back; and what the
 * runtime rewrote under the thread is read whole again, here and in every
 * other window.
 */

const session = {
  id: 'sc',
  agentId: 'claude-code',
  agentName: 'Claude Code',
  state: 'active',
  model: null,
  account: null,
  effort: null,
  models: [],
  turnRunning: false,
  turnStartedAt: null,
  turnEndedAt: null,
  held: true,
  context: { used: 40_000, size: 200_000 },
  background: [],
} as const

const whole: ConversationView = { cleared: false, earlierOpen: false, from: null, clearable: true, forgettable: true, version: 1 }

const talk = (view: Partial<ConversationView> = {}, overrides: Partial<CoordinatorSnapshot> = {}) =>
  coordinatorSnapshot({
    view: { ...whole, ...view },
    items: [items.you('Where were we?'), items.says('On the retry.')],
    ...overrides,
  })

/**
 * The coordinator's whole thread, as the window's store holds it beside the view: what a cleared view's read leaves out
 * too, at the view's version, as the conversation's.
 */
const wholeOf = (read: () => CoordinatorSnapshot) =>
  vi.fn(async ({ threadId }: { readonly threadId: string }) => {
    const now = read()
    return threadId === now.threadId
      ? snapshot({ threadId, conversationVersion: now.view.version, items: now.items, earlier: now.earlier })
      : snapshot()
  })

function Project() {
  return (
    <ProjectView
      model={useProject('p1')}
      board={useBoard('p1')}
      connections={useConnections()}
      settings={useSettingsOf('p1')}
      onTask={vi.fn()}
    />
  )
}

const modelOf = (client: ReturnType<typeof fakeClient>['client']) => {
  const services = servicesFor(client)
  const view = renderHook(() => useProject('p1'), {
    wrapper: ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>,
  })
  return { ...view, services }
}

describe('/clear in the composer', () => {
  it('asks the same question on clearing the view, and is not said to the coordinator', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk()) })
    withServices(<Project />, client)
    const composer = await screen.findByRole('textbox', { name: /Tell the coordinator something/ })
    await userEvent.type(composer, '/clear{Enter}')
    const dialog = await screen.findByRole('dialog', { name: 'Clear chat' })
    expect(
      within(dialog)
        .getByRole('radio', { name: /Clear only the view/ })
        .getAttribute('aria-checked'),
    ).toBe('true')
    expect((composer as HTMLTextAreaElement).value).toBe('')
    expect(client.send).not.toHaveBeenCalled()
    await userEvent.keyboard('{Escape}')
    expect(client.clearView).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(composer)
    // Only asked, and called off: nothing was done, so Undo brings back what was written.
    await userEvent.keyboard(isMac ? '{Meta>}z{/Meta}' : '{Control>}z{/Control}')
    expect((composer as HTMLTextAreaElement).value).toBe('/clear')
  })

  it('keeps what Undo would put back where it is sent with the list of commands closed, and called off', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk()) })
    withServices(<Project />, client)
    const composer = await screen.findByRole('textbox', { name: /Tell the coordinator something/ })
    await userEvent.type(composer, '/clear{Escape}{Enter}')
    await screen.findByRole('dialog', { name: 'Clear chat' })
    expect((composer as HTMLTextAreaElement).value).toBe('')
    await userEvent.keyboard('{Escape}')
    await userEvent.click(composer)
    await userEvent.keyboard(isMac ? '{Meta>}z{/Meta}' : '{Control>}z{/Control}')
    expect((composer as HTMLTextAreaElement).value).toBe('/clear')
    expect(client.send).not.toHaveBeenCalled()
  })

  it('clears only the view once that is pressed', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk()) })
    withServices(<Project />, client)
    await userEvent.type(await screen.findByRole('textbox', { name: /Tell the coordinator something/ }), '/clear{Enter}')
    const dialog = await screen.findByRole('dialog', { name: 'Clear chat' })
    expect(client.clearView).not.toHaveBeenCalled()
    await userEvent.click(within(dialog).getByRole('button', { name: 'Clear the view' }))
    await waitFor(() => expect(client.clearView).toHaveBeenCalledExactlyOnceWith({ threadId: 'thc' }))
    expect(client.forgetConversation).not.toHaveBeenCalled()
  })

  it('forgets nothing until the red button is pressed', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk()) })
    withServices(<Project />, client)
    const composer = await screen.findByRole('textbox', { name: /Tell the coordinator something/ })
    await userEvent.type(composer, '/clear{Enter}')
    const dialog = await screen.findByRole('dialog', { name: 'Clear chat' })
    await userEvent.click(within(dialog).getByRole('radio', { name: /Forget the conversation too/ }))
    await userEvent.keyboard('{Enter}')
    await userEvent.keyboard('{Escape}')
    expect(client.forgetConversation).not.toHaveBeenCalled()
    await userEvent.type(composer, '/clear{Enter}')
    await userEvent.click(within(await screen.findByRole('dialog')).getByRole('radio', { name: /Forget the conversation too/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Clear and forget' }))
    await waitFor(() => expect(client.forgetConversation).toHaveBeenCalledExactlyOnceWith({ threadId: 'thc' }))
    expect(client.clearView).not.toHaveBeenCalled()
  })

  it('offers forgetting, with the view already clear, and says so', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => talk({ cleared: true, clearable: false }, { items: [] })),
    })
    withServices(<Project />, client)
    await userEvent.type(await screen.findByRole('textbox', { name: /Tell the coordinator something/ }), '/clear{Enter}')
    const dialog = await screen.findByRole('dialog', { name: 'Clear chat' })
    expect(
      (within(dialog).getByRole('radio', { name: /Clear only the view.*The view is already clear\./ }) as HTMLButtonElement).disabled,
    ).toBe(true)
    expect(
      within(dialog)
        .getByRole('radio', { name: /Forget the conversation too/ })
        .getAttribute('aria-checked'),
    ).toBe('true')
  })

  it('does nothing where there is no conversation, and still is not said', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ view: { ...whole, clearable: false, forgettable: false } })),
    })
    withServices(<Project />, client)
    const composer = await screen.findByRole('textbox', { name: /Tell the coordinator something/ })
    await userEvent.type(composer, '/clear{Enter}')
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(client.send).not.toHaveBeenCalled()
  })
})

describe('the context ring', () => {
  it('asks on forgetting, from its foot, before Compact', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk({}, { session })) })
    withServices(<Project />, client)
    await userEvent.click(await screen.findByRole('button', { name: /^Context \d+% used$/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Clear chat…' }))
    const dialog = await screen.findByRole('dialog', { name: 'Clear chat' })
    // It opens on the warning, with the red button; the light kind is the way out.
    expect(
      within(dialog)
        .getByRole('radio', { name: /Forget the conversation too/ })
        .getAttribute('aria-checked'),
    ).toBe('true')
    expect(within(dialog).getByRole('button', { name: 'Clear and forget' })).toBeTruthy()
    expect(client.forgetConversation).not.toHaveBeenCalled()
    // The ring closed with the press elsewhere, so focus goes back to the ring.
    await userEvent.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^Context \d+% used$/ }))
  })
})

describe('the line where the view was cleared', () => {
  it('offers the earlier conversation and Undo', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk({ cleared: true }, { items: [items.you('After')] })) })
    withServices(<Project />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Show earlier' }))
    await waitFor(() => expect(client.showEarlier).toHaveBeenCalledExactlyOnceWith({ threadId: 'thc', open: true }))
    await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
    await waitFor(() => expect(client.undoClearView).toHaveBeenCalledExactlyOnceWith({ threadId: 'thc' }))
  })

  it('goes back to now from the earlier conversation', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => talk({ cleared: true, earlierOpen: true }, { items: [items.you('Before')] })),
    })
    withServices(<Project />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Back to now' }))
    await waitFor(() => expect(client.showEarlier).toHaveBeenCalledExactlyOnceWith({ threadId: 'thc', open: false }))
    expect(screen.queryByRole('button', { name: 'Show earlier' })).toBeNull()
  })

  it('is not drawn while the view is whole, or while more of the thread comes before it', async () => {
    const whole = fakeClient({ getCoordinator: vi.fn(async () => talk()) })
    const first = withServices(<Project />, whole.client)
    await screen.findByRole('textbox', { name: /Tell the coordinator something/ })
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull()
    first.unmount()
    const paged = fakeClient({ getCoordinator: vi.fn(async () => talk({ cleared: true }, { earlier: true })) })
    withServices(<Project />, paged.client)
    await screen.findByRole('textbox', { name: /Tell the coordinator something/ })
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull()
  })

  it('keeps its way back with the earlier conversation open, though there is more of it to read', async () => {
    const read = () => talk({ cleared: true, earlierOpen: true, from: 100 }, { earlier: true })
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => read()), getThread: wholeOf(read) })
    withServices(<Project />, client)
    expect(await screen.findByRole('button', { name: 'Back to now' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Undo' })).toBeTruthy()
  })

  it('does not take an empty cleared thread for a new project’s', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => talk({ cleared: true, clearable: false }, { items: [] })),
    })
    withServices(<Project />, client)
    expect(await screen.findByRole('button', { name: 'Undo' })).toBeTruthy()
    expect(screen.queryByText(/connect/i)).toBeNull()
  })
})

describe('the thread, rewritten under the window', () => {
  it('is read whole again once the window clears, shows earlier, undoes or forgets', async () => {
    const getCoordinator = vi.fn(async (_page: { readonly limit?: number }) => talk())
    const { client } = fakeClient({ getCoordinator })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    const reads = () => getCoordinator.mock.calls.filter(([page]) => page.limit === undefined).length
    for (const act_ of [
      () => result.current.clearView(),
      () => result.current.showEarlier(true),
      () => result.current.undoClearView(),
      () => result.current.forgetConversation(),
    ]) {
      const before = reads()
      await act(async () => act_())
      expect(reads()).toBeGreaterThan(before)
    }
    expect(client.clearView).toHaveBeenCalledWith({ threadId: 'thc' })
    expect(client.showEarlier).toHaveBeenCalledWith({ threadId: 'thc', open: true })
    expect(client.undoClearView).toHaveBeenCalledWith({ threadId: 'thc' })
    expect(client.forgetConversation).toHaveBeenCalledWith({ threadId: 'thc' })
  })

  it('is read whole again when another window did it, and the thread shows what is left', async () => {
    let now = talk()
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => now) })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(2))
    now = talk({ cleared: true, clearable: false }, { items: [] })
    act(() => emit(changed('thread', 'thc', 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.view.cleared).toBe(true))
    expect(result.current.coordinator?.items).toEqual([])
  })

  it('starts over when the view was cleared, opened on the earlier conversation, restored or forgotten, though the same items are there', () => {
    const was = talk()
    const [first, second] = was.items
    const held = { ...was, items: [first!, second!] }
    // Pages read before are kept while nothing rewrote the thread under them.
    expect(continued(held, { ...was, items: [second!] }).items).toEqual([first, second])
    // And dropped once something did: a deleted item would otherwise stay in the window.
    const rewritten = { ...was, view: { ...was.view, version: 2 }, items: [second!] }
    expect(continued(held, rewritten).items).toEqual([second])
  })
})

/** A read that stays open until it is answered. */
const deferred = <A,>() => {
  let answer: (value: A) => void = () => undefined
  const promise = new Promise<A>((resolve) => {
    answer = resolve
  })
  return { promise, answer }
}

const at = (item: ThreadItem, sequence: number): ThreadItem => ({ ...item, sequence })

describe('what the window hears of a thread whose view is cleared', () => {
  it('does not bring back an item from before the clear that its agent goes on writing', async () => {
    const streaming = at(items.says('Half of an answer', 'claude-code', 'live'), 4)
    let thread = [at(items.you('Why?'), 3), streaming]
    let now = talk({}, { items: thread })
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => now), getThread: wholeOf(() => ({ ...now, items: thread })) })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(2))
    // Cleared in another window while the agent was answering.
    const cleared = { cleared: true, from: 100, clearable: false, version: 2 }
    now = talk(cleared, { items: [] })
    act(() => emit(changed('thread', 'thc', 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.view.cleared).toBe(true))
    // The agent's next words are of an item before the mark: the view is not theirs. What it says after the mark is.
    act(() => emit(changed('thread_item', 'live', 'thc', 'p1')))
    const after = at(items.says('After', 'claude-code', 'after'), 101)
    now = talk(cleared, { items: [after] })
    thread = [...thread, after]
    act(() => emit(changed('thread_item', 'after', 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.items.map((item) => item.id)).toEqual(['after']))
    expect(client.getThreadItem).not.toHaveBeenCalled()
  })

  it('keeps the earlier conversation to itself while it is open, but for what it already holds', async () => {
    const open = { cleared: true, earlierOpen: true, from: 100, version: 2 }
    const asked = at(items.you('Then'), 4)
    let now = talk(open, { items: [asked, at(items.says('Before', 'claude-code', 'held'), 5)] })
    let thread = now.items
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => now), getThread: wholeOf(() => ({ ...now, items: thread })) })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(2))
    // Something said after the mark, and what it holds said again: the workspace's conversation, as the store reads it.
    thread = [asked, at(items.says('Before, again', 'claude-code', 'held'), 5), at(items.says('Just said', 'claude-code', 'new'), 101)]
    now = talk(open, { items: thread.slice(0, 2) })
    act(() => emit(changed('thread_item', 'new', 'thc', 'p1')))
    act(() => emit(changed('thread_item', 'held', 'thc', 'p1')))
    await waitFor(() =>
      expect(result.current.coordinator?.items.some((item) => item.kind === 'agent_message' && item.content.text === 'Before, again')).toBe(
        true,
      ),
    )
    expect(result.current.coordinator?.items.map((item) => item.id)).not.toContain('new')
    expect(client.getThreadItem).not.toHaveBeenCalled()
  })

  it('drops an earlier page that lands after the view was cleared or the conversation wiped', async () => {
    const page = deferred<CoordinatorSnapshot>()
    let now = talk({}, { earlier: true, items: [at(items.you('Newest'), 30)] })
    const getCoordinator = vi.fn(async ({ before }: { readonly before?: number }) => (before === undefined ? now : page.promise))
    const { client, emit } = fakeClient({ getCoordinator })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.earlier).toBe(true))
    let paging: Promise<void> = Promise.resolve()
    act(() => {
      paging = result.current.loadEarlier(true)
    })
    // Wiped meanwhile, here or in another window: the thread is the same, and holds nothing of what the page has.
    now = talk({ forgettable: false, clearable: false, version: 2 }, { earlier: false, items: [] })
    act(() => emit(changed('thread', 'thc', 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.view.version).toBe(2))
    await act(async () => {
      page.answer(talk({}, { earlier: false, items: [at(items.you('Deleted words'), 2)] }))
      await paging
    })
    expect(result.current.coordinator?.items).toEqual([])
  })

  it('drops a read of its items that lands after the thread was wiped', async () => {
    const read = deferred<CoordinatorSnapshot>()
    let now = talk({}, { items: [at(items.says('Said', 'claude-code', 'said'), 3)] })
    // The store's next read of the conversation, its items, answers late; its head is read as it is.
    let late = false
    let asked = false
    const getCoordinator = vi.fn(async ({ limit }: { readonly limit?: number }) => {
      if (!late || limit !== undefined) return now
      late = false
      asked = true
      return read.promise
    })
    const { client, emit, cursor } = fakeClient({ getCoordinator })
    const { result, services } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(1))
    late = true
    act(() => emit(changed('thread_item', 'said', 'thc', 'p1')))
    await waitFor(() => expect(asked).toBe(true))
    now = talk({ forgettable: false, clearable: false, version: 2 }, { items: [] })
    act(() => emit(changed('thread', 'thc', 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.view.version).toBe(2))
    await act(async () => {
      read.answer(talk({}, { items: [at(items.says('Said, late', 'claude-code', 'said'), 3)] }))
      await Promise.resolve()
    })
    expect(result.current.coordinator?.items).toEqual([])
    await storeSettled(services, cursor(), { threadId: 'thc' })
    expect(result.current.coordinator?.items).toEqual([])
    expect(client.getThreadItem).not.toHaveBeenCalled()
  })
})

describe('a cleared view past what the store holds of the thread', () => {
  /** What the coordinator said at each place in its thread, named by it. */
  const said = (from: number, to: number) =>
    Array.from({ length: to - from }, (_, at_) => at({ ...items.says(`Said at ${from + at_}`), id: `s${from + at_}` }, from + at_))
  const carried: ThreadItem = at(
    { ...items.says('A card'), id: 'card1', kind: 'task', content: { taskId: 't1' } } as unknown as ThreadItem,
    5,
  )
  /** The thread's newest page, as the store reads it: it holds no more of it than that. */
  const newest = (thread: ReadonlyArray<ThreadItem>, view: Partial<ConversationView>) => () =>
    talk({ cleared: true, clearable: false, ...view }, { items: thread.slice(-PAGE), earlier: thread.length > PAGE })

  it('keeps what it carries in from before the mark, older than the store’s newest, as the thread goes on', async () => {
    let thread = [...said(0, 5), carried, ...said(6, 280)]
    const view = { from: 200, version: 2 }
    let now = talk({ cleared: true, clearable: false, ...view }, { items: [carried, ...said(200, 280)] })
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => now), getThread: wholeOf(() => newest(thread, view)()) })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(81))
    const next = at({ ...items.says('Said next'), id: 's280' }, 280)
    thread = [...thread, next]
    now = { ...now, items: [...now.items, next] }
    act(() => emit(changed('thread_item', 's280', 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.items.at(-1)?.id).toBe('s280'))
    expect(result.current.coordinator?.items.map((item) => item.id)).toEqual(['card1', ...said(200, 280).map((item) => item.id), 's280'])
  })

  it('shows the earlier conversation open, though more than a page was said since the mark, and reads it on from there', async () => {
    const thread = said(0, 350)
    const view = { earlierOpen: true, from: 200, version: 2 }
    const getCoordinator = vi.fn(async ({ before }: { readonly before?: number }) =>
      before === undefined
        ? talk({ cleared: true, clearable: false, ...view }, { items: said(100, 200), earlier: true })
        : talk({ cleared: true, clearable: false, ...view }, { items: said(0, 100), earlier: false }),
    )
    const getThread = wholeOf(newest(thread, view))
    const { client } = fakeClient({ getCoordinator, getThread })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(100))
    // The store has read the thread's newest, all of it since the mark: the view keeps its own.
    await waitFor(() => expect(getThread).toHaveBeenCalledWith({ threadId: 'thc' }))
    await act(async () => {})
    expect(result.current.coordinator?.items[0]?.id).toBe('s100')
    expect(result.current.coordinator?.earlier).toBe(true)
    // Show earlier reads the view's page before its oldest, as the coordinator's own.
    await act(() => result.current.loadEarlier())
    expect(getCoordinator).toHaveBeenLastCalledWith({ projectId: 'p1', before: 100, limit: PAGE })
    expect(result.current.coordinator?.items.map((item) => item.id)).toEqual(said(0, 200).map((item) => item.id))
    expect(result.current.coordinator?.earlier).toBe(false)
    expect(getThread).not.toHaveBeenCalledWith(expect.objectContaining({ before: expect.any(Number) }))
  })
})

describe('what the thread shows of words still being written, by its view', () => {
  /** A thread of one item after the mark, with the view as given. */
  const read = (view: Partial<ConversationView>, held: ReadonlyArray<ThreadItem> = [at(items.you('After'), 101)]) =>
    talk({ cleared: true, from: 100, clearable: false, ...view }, { items: held })

  it('does not show words of an item before the mark, and shows those after it', async () => {
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => read({})), getThread: wholeOf(() => read({})) })
    withServices(<Project />, client)
    expect(await screen.findByText('After')).toBeTruthy()
    // The thread shows the words heard last, so the one the view leaves out comes after.
    act(() => emit(streamed('new', 'Said after the clear', 'thc', 'agent_message', 'claude-code', 101)))
    act(() => emit(streamed('old', 'Said before the clear', 'thc', 'agent_message', 'claude-code', 4)))
    expect(await screen.findByText(/Said after the clear/)).toBeTruthy()
    expect(screen.queryByText(/Said before the clear/)).toBeNull()
  })

  it('takes the words away as the view is cleared mid-answer, and not again as the agent goes on', async () => {
    const thread = [at(items.you('Why?'), 3)]
    let now = talk({}, { items: thread })
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => now), getThread: wholeOf(() => ({ ...now, items: thread })) })
    withServices(<Project />, client)
    expect(await screen.findByText('Why?')).toBeTruthy()
    act(() => emit(streamed('live', 'Half of an answer', 'thc', 'agent_message', 'claude-code', 4)))
    expect(await screen.findByText('Half of an answer')).toBeTruthy()
    // Cleared in another window while the agent is answering.
    now = read({ version: 2 }, [])
    act(() => emit(changed('thread', 'thc', 'thc', 'p1')))
    await waitFor(() => expect(screen.queryByText('Half of an answer')).toBeNull())
    act(() => emit(streamed('live', 'Half of an answer, and the rest', 'thc', 'agent_message', 'claude-code', 4)))
    act(() => emit(streamed('after', 'And a new one', 'thc', 'agent_message', 'claude-code', 101)))
    expect(await screen.findByText('And a new one')).toBeTruthy()
    expect(screen.queryByText(/Half of an answer/)).toBeNull()
  })

  it('shows only the earlier conversation’s words while it is open', async () => {
    const open = () => read({ earlierOpen: true, version: 2 }, [at(items.you('Then'), 4)])
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => open()), getThread: wholeOf(open) })
    withServices(<Project />, client)
    expect(await screen.findByText('Then')).toBeTruthy()
    act(() => emit(streamed('early', 'Said then', 'thc', 'agent_message', 'claude-code', 5)))
    act(() => emit(streamed('late', 'Said now', 'thc', 'agent_message', 'claude-code', 101)))
    expect(await screen.findByText(/Said then/)).toBeTruthy()
    expect(screen.queryByText(/Said now/)).toBeNull()
  })

  it('takes the words away as the conversation is wiped', async () => {
    let now = talk({}, { items: [at(items.you('Why?'), 3)] })
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => now) })
    withServices(<Project />, client)
    expect(await screen.findByText('Why?')).toBeTruthy()
    act(() => emit(streamed('live', 'Half of an answer', 'thc', 'agent_message', 'claude-code', 4)))
    expect(await screen.findByText('Half of an answer')).toBeTruthy()
    now = talk({ clearable: false, forgettable: false, version: 2 }, { items: [] })
    act(() => emit(changed('thread', 'thc', 'thc', 'p1')))
    await waitFor(() => expect(screen.queryByText('Half of an answer')).toBeNull())
  })
})

describe('a clear, from its press', () => {
  /** An answer the test gives when it says, as a busy runtime's. */
  const later = () => {
    let settle: { resolve: () => void; reject: (failure: unknown) => void } = { resolve: () => undefined, reject: () => undefined }
    const promise = new Promise<void>((resolve, reject) => (settle = { resolve, reject }))
    return { promise, ...settle }
  }
  const card: ThreadItem = { ...items.says('A card'), id: 'card1', kind: 'task', content: { taskId: 't1' } } as unknown as ThreadItem
  const ids = (model: { coordinator: CoordinatorSnapshot | null }) => model.coordinator?.items.map((item) => item.id)

  it.each([
    ['clearing the view', (model: ReturnType<typeof useProject>) => model.clearView()],
    ['forgetting the conversation', (model: ReturnType<typeof useProject>) => model.forgetConversation()],
  ] as const)(
    'takes the conversation from the thread at once on %s, keeping the cards that may be open, through a read from before it',
    async (_name, press) => {
      const before = talk({}, { items: [items.you('Where were we?'), card, items.says('On the retry.')] })
      const getCoordinator = vi.fn(async () => structuredClone(before))
      let thread = before
      const { client, emit } = fakeClient({ getCoordinator, getThread: wholeOf(() => thread) })
      const rewritten = later()
      vi.mocked(client.clearView).mockReturnValue(rewritten.promise)
      vi.mocked(client.forgetConversation).mockReturnValue(rewritten.promise)
      const { result } = modelOf(client)
      await waitFor(() => expect(result.current.coordinator).not.toBeNull())
      act(() => void press(result.current))
      expect(ids(result.current)).toEqual(['card1'])
      // The whole thread read again from before the runtime rewrote it: the conversation stays gone.
      getCoordinator.mockClear()
      act(() => emit(changed('thread', 'thc', 'thc', 'p1')))
      await waitFor(() => expect(getCoordinator).toHaveBeenCalled())
      await act(async () => {})
      expect(ids(result.current)).toEqual(['card1'])
      // Rewritten, and read so: from then on, the thread as read.
      thread = talk({ cleared: true, from: 9, version: 2 }, { items: [card, { ...items.says('Fresh.'), id: 'n1' }] })
      getCoordinator.mockImplementation(async () => structuredClone(thread))
      await act(async () => rewritten.resolve())
      await waitFor(() => expect(ids(result.current)).toEqual(['card1', 'n1']))
    },
  )

  it('puts the conversation back where the clear failed, saying why', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk()) })
    vi.mocked(client.clearView).mockRejectedValue(new ApiError({ reason: 'NothingToClear', message: 'There is nothing to clear.' }))
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(2))
    await act(() => result.current.clearView())
    expect(result.current.coordinator?.items).toHaveLength(2)
    expect(result.current.error).toBe('There is nothing to clear.')
  })
})

describe('a message taken back from the coordinator’s queue', () => {
  const queued: ThreadItem = { ...items.you('Then the docs', { state: 'queued', interrupting: false }), id: 'q1' }
  const stateOf = (coordinator: CoordinatorSnapshot | null) => {
    const item = coordinator?.items.find((one) => one.id === 'q1')
    return item?.kind === 'user_message' ? item.input?.state : undefined
  }

  it('is out of the queue from the press, though a read of it from before lands, and back where the coordinator had it', async () => {
    let now = talk({}, { session, items: [items.says('On it.'), queued] })
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => now) })
    let refuse: (failure: unknown) => void = () => undefined
    vi.mocked(client.takeBack).mockImplementation(() => new Promise<void>((_, reject) => (refuse = reject)))
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    const refused = vi.fn()
    act(() => void result.current.takeBack('q1', refused))
    expect(stateOf(result.current.coordinator)).toBe('withdrawn')
    // What still waits is read again, as a message is delivered, with what the coordinator said meanwhile: it hasn't
    // taken it back yet.
    now = { ...now, items: [...now.items, { ...items.says('Reading.'), id: 'r1' }] }
    act(() => emit(changed('user_input', 'in1', 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.items.map((item) => item.id)).toContain('r1'))
    expect(stateOf(result.current.coordinator)).toBe('withdrawn')
    await act(async () => refuse(new ApiError({ reason: 'AlreadyDelivered', message: 'The coordinator has it already.' })))
    expect(stateOf(result.current.coordinator)).toBe('queued')
    expect(refused).toHaveBeenCalled()
    expect(result.current.error).toBe('The coordinator has it already.')
    expect(client.getThreadItem).not.toHaveBeenCalled()
  })

  it('says it now, at once, and never twice where the coordinator had read it', async () => {
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => talk({}, { session, items: [items.says('On it.'), queued] })) })
    vi.mocked(client.takeBack).mockRejectedValue(new ApiError({ reason: 'AlreadyDelivered', message: 'The coordinator has it already.' }))
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    const unsent = vi.fn()
    act(() => result.current.sayQueuedNow('q1', 'Then the docs', undefined, unsent))
    expect(stateOf(result.current.coordinator)).toBe('withdrawn')
    expect(result.current.coordinator?.items.filter((item) => item.kind === 'user_message')).toHaveLength(2)
    await waitFor(() => expect(result.current.error).toBe('The coordinator has it already.'))
    expect(client.send).not.toHaveBeenCalled()
    expect(unsent).not.toHaveBeenCalled()
  })
})
