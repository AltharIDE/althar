import { act, render, renderHook, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Activity, type ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { ApiError, type CodeFound, type CoordinatorSnapshot, PAGE, type WatchEvent } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import type { Client } from '../../../../src/renderer/data/client'
import { ServicesProvider } from '../../../../src/renderer/data/Services'
import { forgetPages, pages } from '../../../../src/renderer/features/browser/pages'
import { useBoard } from '../../../../src/renderer/features/board/useBoard'
import { useConnections } from '../../../../src/renderer/features/connections/useConnections'
import { hostNameOf, partsOf, trackersOf, trackerUrlOf } from '../../../../src/renderer/features/project/front'
import { ProjectView } from '../../../../src/renderer/features/project/ProjectView'
import { useProject } from '../../../../src/renderer/features/project/useProject'
import { keys } from '../../../../src/renderer/data/reads'
import { locallyReading, queuedOf, queueShown, readingLocallyOf } from '../../../../src/renderer/shared/items/items'
import {
  card,
  change,
  changed,
  connectionList,
  coordinatorSnapshot,
  fakeClient,
  fakeHost,
  fakePagesHost,
  items,
  project,
  streamed,
} from '../../../fixtures'
import { servicesFor, useSettingsOf, withServices } from '../../../render'

/*
 * A project's Talk room where the rest of its tests don't go: the model
 * before the coordinator's thread is read, and what it leaves alone for
 * other projects and threads; a task's card with its issue, its earlier pull
 * requests, who holds the places it waits for, and its ending changed; the
 * composer's handover and queue when Althar doesn't take what was said, and a
 * pick made while another agent takes over; and what the front page makes of
 * trackers it can't place.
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
  context: null,
  background: [],
} as const

const modelOf = (client: Client) => {
  const services = servicesFor(client)
  return renderHook(() => useProject('p1'), {
    wrapper: ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>,
  })
}

function Project({ onTask = vi.fn(), room }: { onTask?: (threadId: string) => void; room?: Room }) {
  return (
    <ProjectView
      model={useProject('p1')}
      board={useBoard('p1')}
      connections={useConnections()}
      settings={useSettingsOf('p1')}
      onTask={onTask}
      {...(room === undefined ? {} : { room })}
    />
  )
}

describe('the Talk room’s model, before the coordinator’s thread is read', () => {
  it('says, stops, compacts and takes back nothing, and shows the thread from the first head it reads', async () => {
    // The thread's first read never comes back; a read of its head does.
    const getCoordinator = vi.fn(({ limit }: { readonly limit?: number }) =>
      limit === undefined ? new Promise<CoordinatorSnapshot>(() => undefined) : Promise.resolve(coordinatorSnapshot()),
    )
    const { client, emit } = fakeClient({ getCoordinator })
    const { result } = modelOf(client)
    // What arrives for it before then changes nothing.
    act(() => emit({ _tag: 'Launches', projectId: 'p1', launches: [] } as WatchEvent))
    act(() => emit({ _tag: 'Context', threadId: 'thc', used: 10, size: 100 } as WatchEvent))
    act(() => emit(changed('task', 't1', 'th1', 'p1')))
    await act(async () => result.current.loadEarlier())
    expect(result.current.coordinator).toBeNull()
    expect(await act(async () => result.current.takeBack('i1'))).toBe(true)

    await act(async () => {
      await Promise.all([
        result.current.interrupt(),
        result.current.compact(),
        result.current.say('Hello', null),
        result.current.sayNow('Now'),
        result.current.handOver({ agentId: 'codex', model: null, effort: null }, 'Over to you'),
      ])
    })
    expect(client.interrupt).not.toHaveBeenCalled()
    expect(client.compactContext).not.toHaveBeenCalled()
    expect(client.send).not.toHaveBeenCalled()
    expect(client.startSession).not.toHaveBeenCalled()
    expect(client.switchAgent).not.toHaveBeenCalled()
    expect(client.getThreadItem).not.toHaveBeenCalled()
    expect(getCoordinator).toHaveBeenCalledWith({ projectId: 'p1', limit: 0 })
    expect(result.current.coordinator?.threadId).toBe('thc')
  })
})

describe('the Talk room’s model, once the thread is read', () => {
  const read = (overrides: Partial<CoordinatorSnapshot> = {}) => {
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => coordinatorSnapshot(overrides)) })
    const model = modelOf(client)
    return { client, emit, ...model }
  }

  it('reads what it hears once its screen shows again, though it was hidden with a read gathered (`KeptScreens`)', async () => {
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => coordinatorSnapshot()) })
    const services = servicesFor(client)
    let mode: 'visible' | 'hidden' = 'visible'
    const { result, rerender } = renderHook(() => useProject('p1'), {
      wrapper: ({ children }: { children: ReactNode }) => (
        <ServicesProvider value={services}>
          <Activity mode={mode}>{children}</Activity>
        </ServicesProvider>
      ),
    })
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    // The coordinator's thread changes, and the person goes to a task before its head is read again.
    act(() => emit(changed('session', 's1', 'thc', 'p1')))
    mode = 'hidden'
    rerender()
    mode = 'visible'
    rerender()
    vi.mocked(client.getCoordinator).mockClear()
    act(() => emit(changed('session', 's1', 'thc', 'p1')))
    await waitFor(() => expect(client.getCoordinator).toHaveBeenCalledWith({ projectId: 'p1', limit: 0 }))
  })

  describe('what the coordinator was still saying when the window stopped hearing it', () => {
    // A reply heard part way, then a page and more said since: the thread is read again from its newest page, without the reply.
    const unheard = async (stop: (screen: { emit: (event: WatchEvent) => void; rewatch: () => void; hide: () => void }) => void) => {
      const reply = { ...items.says('I’ve planned it as you asked.', 'claude-code', 'old'), sequence: 2 }
      const getCoordinator = vi.fn(async () =>
        coordinatorSnapshot({ session, items: [{ ...items.you('Load earlier turns'), sequence: 1 }, reply] }),
      )
      const { client, emit, rewatch } = fakeClient({ getCoordinator })
      const services = servicesFor(client)
      let mode: 'visible' | 'hidden' = 'visible'
      const { result, rerender } = renderHook(() => useProject('p1'), {
        wrapper: ({ children }: { children: ReactNode }) => (
          <ServicesProvider value={services}>
            <Activity mode={mode}>{children}</Activity>
          </ServicesProvider>
        ),
      })
      await waitFor(() => expect(result.current.coordinator?.items).toHaveLength(2))
      act(() => emit(streamed('old', 'I’ve planned it as you asked. Earlier turns load as you scroll. A small indicator app', 'thc')))
      expect(result.current.streaming.read().get('old')?.text).toMatch(/indicator app$/)
      stop({
        emit,
        rewatch: () => act(() => rewatch()),
        hide: () => {
          mode = 'hidden'
          rerender()
        },
      })
      // The store wrote the rest of the reply, and a page more since; the person sent something, and a new turn runs.
      const newer = [
        { ...items.you('The coordinator should be able to also accept and merge tasks'), sequence: 2 + PAGE },
        { ...items.tool({ title: 'git fetch', toolKind: 'execute', status: 'in_progress' }), sequence: 3 + PAGE },
      ]
      getCoordinator.mockResolvedValue(coordinatorSnapshot({ session: { ...session, turnRunning: true }, items: newer, earlier: true }))
      // The workspace says so, and the store reads it: the screen shows it as it shows again, its head read again with it.
      act(() => emit(changed('thread_item', newer[0]!.id, 'thc')))
      mode = 'visible'
      rerender()
      await act(async () => services.cache.refetchQueries({ queryKey: keys.coordinator('p1') }))
      await waitFor(() => expect(result.current.coordinator?.items.map((item) => item.id)).toEqual(newer.map((item) => item.id)))
      return result.current.streaming.read()
    }

    it('goes once the screen is hidden (`KeptScreens`), and doesn’t show under the turn that runs after', async () => {
      expect([...(await unheard(({ hide }) => hide())).keys()]).toEqual([])
    })

    it('goes once the watch listens again after it broke', async () => {
      expect([...(await unheard(({ rewatch }) => rewatch())).keys()]).toEqual([])
    })

    it('never shows under the person’s new message, in the turn that answers it', async () => {
      const reply = { ...items.says('I’ve planned it as you asked.', 'claude-code', 'old'), sequence: 2 }
      const getCoordinator = vi.fn(async () =>
        coordinatorSnapshot({ session, items: [{ ...items.you('Load earlier turns'), sequence: 1 }, reply] }),
      )
      const { client, emit } = fakeClient({ getCoordinator })
      const services = servicesFor(client)
      const shown = (mode: 'visible' | 'hidden') => (
        <ServicesProvider value={services}>
          <Activity mode={mode}>
            <Project room={Room.Talk} />
          </Activity>
        </ServicesProvider>
      )
      const { rerender } = render(shown('visible'))
      await screen.findByText('I’ve planned it as you asked.')
      act(() => emit(streamed('old', 'I’ve planned it as you asked. A small indicator app', 'thc')))
      expect(await screen.findByText('I’ve planned it as you asked. A small indicator app')).toBeTruthy()
      // The person goes to a task while it says the rest; meanwhile a page more is said, then their new message, and a turn on it.
      rerender(shown('hidden'))
      const newer = [
        { ...items.you('The coordinator should be able to also accept and merge tasks'), sequence: 2 + PAGE },
        { ...items.tool({ title: 'git fetch', toolKind: 'execute', status: 'in_progress' }), sequence: 3 + PAGE },
      ]
      getCoordinator.mockResolvedValue(
        coordinatorSnapshot({
          session: { ...session, turnRunning: true, turnStartedAt: new Date().toISOString() },
          items: newer,
          earlier: true,
        }),
      )
      act(() => emit(changed('thread_item', newer[0]!.id, 'thc')))
      rerender(shown('visible'))
      await act(async () => services.cache.refetchQueries({ queryKey: keys.coordinator('p1') }))
      await screen.findByText('The coordinator should be able to also accept and merge tasks')
      expect(screen.queryByText(/A small indicator app/)).toBeNull()
    })
  })

  it('lets go of words streamed once the thread, read whole again, holds them all', async () => {
    const getCoordinator = vi.fn(async () => coordinatorSnapshot({ items: [{ ...items.says('Hel', 'claude-code', 'm'), sequence: 1 }] }))
    const { client, emit } = fakeClient({ getCoordinator })
    const services = servicesFor(client)
    const { result } = renderHook(() => useProject('p1'), {
      wrapper: ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>,
    })
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    act(() => emit(streamed('m', 'Hello', 'thc')))
    expect(result.current.streaming.read().has('m')).toBe(true)
    getCoordinator.mockResolvedValue(coordinatorSnapshot({ items: [{ ...items.says('Hello there', 'claude-code', 'm'), sequence: 1 }] }))
    // Said in full: the store reads it as the workspace says so.
    act(() => emit(changed('thread_item', 'm', 'thc')))
    await waitFor(() => expect(result.current.streaming.read().has('m')).toBe(false))
  })

  it('compacts the coordinator’s context', async () => {
    const { client, result } = read({ session })
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    await act(async () => result.current.compact())
    expect(client.compactContext).toHaveBeenCalledWith({ threadId: 'thc' })
  })

  it('leaves runs of other projects, and context said of other threads or before a session, alone', async () => {
    const launch = {
      id: 'proc_1',
      taskId: null,
      runnableId: 'rnbl_dev',
      where: 'main',
      command: 'bun run dev',
      url: null,
      startedAt: '2026-10-01T09:00:00.000Z',
      ended: null,
    }
    const { emit, result } = read()
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    act(() => emit({ _tag: 'Launches', projectId: 'p2', launches: [launch] } as WatchEvent))
    act(() => emit({ _tag: 'Context', threadId: 'th-other', used: 10, size: 100 } as WatchEvent))
    act(() => emit({ _tag: 'Context', threadId: 'thc', used: 10, size: 100 } as WatchEvent))
    expect(result.current.coordinator?.launches).toEqual([])
    expect(result.current.coordinator?.session).toBeNull()
    act(() => emit({ _tag: 'Launches', projectId: 'p1', launches: [launch] } as WatchEvent))
    await waitFor(() => expect(result.current.coordinator?.launches).toEqual([launch]))
  })

  it('moves no coordinator that isn’t running, and starts none for a message with no agent picked', async () => {
    const { client, result } = read()
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    await act(async () => result.current.choose({ agentId: 'codex', model: 'gpt-5.2', effort: null }))
    expect(client.switchAgent).not.toHaveBeenCalled()
    expect(client.setModel).not.toHaveBeenCalled()
    expect(await act(async () => result.current.say('Plan it', null))).toBe(true)
    expect(client.startSession).not.toHaveBeenCalled()
    expect(client.send).toHaveBeenCalledWith({ threadId: 'thc', body: 'Plan it', disposition: 'after_current' })
  })

  it('releases an accepted idle send when no coordinator session appears, even before its stored copy arrives', async () => {
    const first = coordinatorSnapshot({ accepting: 'now', session: null })
    const { client, emit } = fakeClient({ getCoordinator: vi.fn(async () => first) })
    const { result } = modelOf(client)
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    expect(await act(async () => result.current.say('No session', null))).toBe(true)
    const optimistic = result.current.coordinator!.items.at(-1)!
    expect(locallyReading(optimistic)).toBe(true)
    await waitFor(() => expect(locallyReading(optimistic)).toBe(false))
    await waitFor(() => expect(result.current.coordinator?.items.at(-1)).toMatchObject({ input: { claimed: false } }))
    const stored = { ...items.you('No session', { state: 'queued', interrupting: false }), id: 'not-started', sequence: 1 }
    // The workspace's conversation has it, as the store reads it.
    vi.mocked(client.getCoordinator).mockResolvedValue({ ...first, items: [...first.items, stored] })
    act(() => emit(changed('thread_item', stored.id, 'thc', 'p1')))
    await waitFor(() => expect(result.current.coordinator?.items.some((item) => item.id === stored.id)).toBe(true))
    const head = result.current.coordinator!
    expect(
      queuedOf(
        head.items,
        queueShown(head.session, result.current.pending, head.accepting, head.items),
        readingLocallyOf(head.session, head.accepting),
      ).map((item) => item.text),
    ).toEqual(['No session'])
  })

  it('shows a dictated message as dictated while it is on its way, and takes back nothing still on its way', async () => {
    let delivered: () => void = () => undefined
    const { client, result } = read({ session })
    vi.mocked(client.send).mockImplementation(() => new Promise<void>((resolve) => (delivered = resolve)))
    await waitFor(() => expect(result.current.coordinator).not.toBeNull())
    let said: Promise<boolean> = Promise.resolve(false)
    act(() => void (said = result.current.say('Spoken words', null, { sent: [], pictures: [], files: [], attached: [], dictated: true })))
    const shown = result.current.coordinator?.items.at(-1)
    expect(shown).toMatchObject({ kind: 'user_message', content: { text: 'Spoken words' }, input: { dictated: true } })
    expect(await act(async () => result.current.takeBack(shown?.id ?? ''))).toBe(false)
    expect(client.takeBack).not.toHaveBeenCalled()
    await act(async () => {
      delivered()
      await said
    })
    expect(client.send).toHaveBeenCalledWith({ threadId: 'thc', body: 'Spoken words', disposition: 'after_current', dictated: true })
  })
})

describe('a task’s card in the Talk room', () => {
  /**
   * The projects as the workspace lists them, naming the project's coordinator's thread: the store reads that conversation
   * again, its cards with it, as the project's tasks move.
   */
  const listed = () => vi.fn(async () => ({ cursor: 0, projects: [{ ...project, coordinatorThreadId: 'thc' }] }))

  const talking = async (...cards: ReadonlyArray<ReturnType<typeof card>>) => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: cards.map((one, i) => items.card(one, `c${i}`)) })),
    })
    withServices(<Project />, client)
    return client
  }

  it('names the issue it came from, and its pull request after those of its earlier rounds', async () => {
    await talking(
      card({
        phase: 'running',
        step: 'implement',
        issue: { product: 'linear', key: 'KES-231', title: 'Retries', url: 'https://linear.app/acme/issue/KES-231' },
        change: change({ number: 14 }),
        earlier: [change({ number: 7 }), change({ number: 9 })],
      }),
    )
    expect(await screen.findByText('KES-231')).toBeTruthy()
    // The latest alone: no list of the earlier rounds' pull requests.
    expect(screen.getByText('PR #14')).toBeTruthy()
    expect(screen.queryByText(/PR #7/)).toBeNull()
  })

  it('says why work its lead couldn’t finish needs you, as the board says it, opening it rather than answering', async () => {
    const why = 'The lead couldn’t resolve the conflict with main, in README.md.'
    await talking(card({ phase: 'ready', handedBack: why, plan: null }))
    const shown = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(shown.getByText(why)).toBeTruthy()
    expect(shown.getByText('Merge conflict')).toBeTruthy()
    expect(shown.getByRole('button', { name: /Open task/ })).toBeTruthy()
    expect(shown.queryByText('Needs you')).toBeNull()
  })

  it('follows its task once its question is answered: checks its lead brought to you are not ready to accept, not a question', async () => {
    const asking = card({ phase: 'waiting', step: 'review', plan: null })
    const why = 'OpenRouter is out of credit: both evals get 402 Payment Required.'
    const { client, emit } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.card(asking, 'c0')] })),
      listProjects: listed(),
    })
    withServices(<Project />, client)
    const theCard = async () => within(await screen.findByRole('article', { name: 'Add a retry' }))
    // Its step waits on the person: it asks, and the card answers it.
    expect((await theCard()).getByText('Needs you')).toBeTruthy()
    expect((await theCard()).getByRole('button', { name: /Answer/ })).toBeTruthy()
    // Answered, it went on to its checks, which its lead brought to the person as nothing it can fix: the store reads the
    // coordinator's conversation again, the card with it.
    vi.mocked(client.getCoordinator).mockImplementation(async () =>
      coordinatorSnapshot({
        items: [items.card(card({ phase: 'ready', step: 'review', plan: null, change: change({ draft: false }), checksBack: why }), 'c0')],
      }),
    )
    act(() => emit(changed('task', 't1', 'th1', 'p1')))
    await waitFor(async () => expect((await theCard()).queryByText('Needs you')).toBeNull())
    const shown = await theCard()
    expect(shown.getByText('Not ready to accept')).toBeTruthy()
    expect(shown.getByText(why)).toBeTruthy()
    expect(shown.queryByRole('button', { name: /Answer/ })).toBeNull()
    expect(shown.getByRole('button', { name: /Open task/ })).toBeTruthy()
  })

  it('follows its open pull request as the board does, its checks running, failing and passing, with no reason handed back', async () => {
    const asking = card({ phase: 'waiting', step: 'review', plan: null, change: change({ draft: false }) })
    const { client, emit } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.card(asking, 'c0')] })),
      listProjects: listed(),
    })
    withServices(<Project />, client)
    const theCard = async () => within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect((await theCard()).getByText('Needs you')).toBeTruthy()
    // The same pull request, as each look at it says it stands now.
    const moved = async (
      checks: ReturnType<typeof change>['checks'],
      gone: string,
      at: { readonly phase: 'ready' | 'running'; readonly step: string } = { phase: 'ready', step: 'review' },
      more: Partial<ReturnType<typeof change>> = {},
    ) => {
      vi.mocked(client.getCoordinator).mockImplementation(async () =>
        coordinatorSnapshot({
          items: [
            items.card(card({ ...at, plan: null, summary: 'Fixed the evals.', change: change({ draft: false, checks, ...more }) }), 'c0'),
          ],
        }),
      )
      act(() => emit(changed('task', 't1', 'th1', 'p1')))
      await waitFor(async () => expect((await theCard()).queryByText(gone)).toBeNull())
      return theCard()
    }
    const list = [
      { name: 'test', state: 'running' as const, summary: null },
      { name: 'lint', state: 'passed' as const, summary: null },
    ]
    // Answered, its checks run: under way, as the runtime says it, not the person's, and not ready either.
    const running = await moved({ outcome: 'running', passed: 1, failed: 0, running: 1, total: 2, failing: [], list }, 'Needs you', {
      phase: 'running',
      step: 'checks_running',
    })
    expect(running.getByText('Checks running')).toBeTruthy()
    expect(running.queryByText('Ready')).toBeNull()
    expect(running.queryByRole('button', { name: /Answer/ })).toBeNull()
    // Commits only the person pushes while they run: theirs, asked to push, never "Ready" as one ready to accept is.
    const toPush = await moved(
      { outcome: 'running', passed: 1, failed: 0, running: 1, total: 2, failing: [], list },
      'Checks running',
      { phase: 'ready', step: 'review' },
      { localHead: 'def456', unpushed: 2 },
    )
    expect(toPush.getByText('Push its commits')).toBeTruthy()
    expect(toPush.queryByText('Ready')).toBeNull()
    // They fail, and its lead handed nothing back: not ready to accept, saying which failed, as the board's card does.
    const failed = await moved(change().checks, 'Push its commits')
    expect(failed.getByText('Not ready to accept')).toBeTruthy()
    expect(failed.getByText('test failed')).toBeTruthy()
    expect(failed.queryByText('Ready')).toBeNull()
    expect(failed.getByRole('button', { name: /Open task/ })).toBeTruthy()
    // They pass: ready, with what it did.
    const passed = await moved(
      {
        outcome: 'passed',
        passed: 2,
        failed: 0,
        running: 0,
        total: 2,
        failing: [],
        list: list.map((one) => ({ ...one, state: 'passed' as const })),
      },
      'Not ready to accept',
    )
    expect(passed.getByText('Ready')).toBeTruthy()
    expect(passed.getByText('Fixed the evals.')).toBeTruthy()
  })

  it('shows where its task stands now when the thread is read afresh, as after a reload or a restart', async () => {
    const why = 'OpenRouter is out of credit: both evals get 402 Payment Required.'
    const asking = items.card(card({ phase: 'waiting', step: 'review', plan: null }), 'c0')
    const first = fakeClient({ getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [asking] })) })
    const before = withServices(<Project />, first.client)
    expect(within(await screen.findByRole('article', { name: 'Add a retry' })).getByText('Needs you')).toBeTruthy()
    before.unmount()
    // Read again from nothing: the runtime gives the same item where its task stands now, and nothing of what it showed stays.
    const movedOn = card({ phase: 'ready', step: 'review', plan: null, change: change({ draft: false }), checksBack: why })
    const again = fakeClient({ getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.card(movedOn, 'c0')] })) })
    withServices(<Project />, again.client)
    const shown = within(await screen.findByRole('article', { name: 'Add a retry' }))
    expect(shown.getByText('Not ready to accept')).toBeTruthy()
    expect(shown.getByText(why)).toBeTruthy()
    expect(shown.queryByText('Needs you')).toBeNull()
    expect(shown.queryByRole('button', { name: /Answer/ })).toBeNull()
  })

  it('names who holds the places it waits for, and stops what one left running', async () => {
    const holders = [
      {
        taskId: 't9',
        title: 'Run the suite',
        threadId: 'th9',
        kept: true,
        running: [{ id: 'bg1', command: 'bun test --watch', url: null, startedAt: '2026-10-01T09:00:00.000Z', ended: null }],
      },
    ]
    const client = await talking(card({ phase: 'running', step: 'implement', queued: { busy: 4, atOnce: 4, holders } }))
    expect(await screen.findByRole('button', { name: /^Keeping a place/ })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: /^Keeping a place/ }))
    const list = within(await screen.findByRole('dialog', { name: 'Keeping a place' }))
    await userEvent.click(list.getByRole('button', { name: 'Stop bun test --watch' }))
    await waitFor(() => expect(client.stopBackground).toHaveBeenCalledWith({ threadId: 'th9', id: 'bg1' }))
  })

  it('names who holds the places once, under the newest of several waiting tasks', async () => {
    const holders = [
      {
        taskId: 't9',
        title: 'Start the dev server',
        threadId: 'th9',
        kept: true,
        running: [{ id: 'bg1', command: 'bun dev', url: null, startedAt: '2026-10-01T09:00:00.000Z', ended: null }],
      },
    ]
    const waiting = (n: number) =>
      card({
        taskId: `w${n}`,
        threadId: `thw${n}`,
        slug: `waits-${n}`,
        phase: 'running',
        step: 'implement',
        queued: { busy: 4, atOnce: 4, holders },
      })
    const client = await talking(waiting(1), waiting(2), waiting(3))
    expect(await screen.findAllByText('Waiting · 4 agents busy')).toHaveLength(3)
    const pills = screen.getAllByRole('button', { name: /^Keeping a place/ })
    expect(pills).toHaveLength(1)
    // It sits under the lowest card.
    const last = screen.getAllByText('Waiting · 4 agents busy').at(-1)!
    expect(last.compareDocumentPosition(pills[0]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    await userEvent.click(pills[0]!)
    const list = within(await screen.findByRole('dialog', { name: 'Keeping a place' }))
    await userEvent.click(list.getByRole('button', { name: 'Stop bun dev' }))
    await waitFor(() => expect(client.stopBackground).toHaveBeenCalledWith({ threadId: 'th9', id: 'bg1' }))
  })

  it('names active holders in the card without offering background stop controls', async () => {
    const holders = [
      { taskId: 't9', title: 'Run the suite', threadId: 'th9', kept: false, running: [] },
      { taskId: 't8', title: 'Fix the login', threadId: null, kept: false, running: [] },
    ]
    await talking(card({ phase: 'running', step: 'implement', queued: { busy: 4, atOnce: 4, holders } }))
    expect(await screen.findByText('Waiting · 4 agents busy')).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Keeping a place/ })).toBeNull()
  })

  it.each([
    ['none', /Push the branch only/, /Open a draft PR/, 'draft'],
    ['draft', /Open a draft PR/, /Open a PR for review/, 'ready'],
  ] as const)('changes a plan that ends in %s to end as the person picks', async (end, shown, picked, to) => {
    const client = await talking(card({ plan: { ...card().plan!, end } }))
    await userEvent.click(await screen.findByRole('button', { name: shown }))
    await userEvent.click(await screen.findByRole('menuitemradio', { name: picked }))
    await waitFor(() => expect(client.changePlan).toHaveBeenLastCalledWith({ planId: 'pln1', steps: expect.any(Array), end: to }))
  })

  it('shows where a plan works, why, and who works Local now, and moves it as the person picks (ADR-091)', async () => {
    const plan = card().plan!
    const client = await talking(
      card({
        plan: { ...plan, worksIn: 'worktree', worksInWhy: null, localTaken: { taskId: 't7', title: 'Dark mode for Settings' } },
      }),
    )
    const where = await screen.findByRole('radiogroup', { name: 'Works in' })
    expect(within(where).getByRole('radio', { name: 'Worktree' }).getAttribute('aria-checked')).toBe('true')
    expect(screen.getByText('Local is taken by Dark mode for Settings.')).toBeTruthy()
    await userEvent.click(within(where).getByRole('radio', { name: 'Local' }))
    await waitFor(() =>
      expect(client.changePlan).toHaveBeenLastCalledWith({ planId: 'pln1', steps: expect.any(Array), end: plan.end, worksIn: 'checkout' }),
    )
    expect(await screen.findByText('Waits for Dark mode for Settings.')).toBeTruthy()
  })

  it('says what a plan started Local waits for, where the clock was', async () => {
    await talking(
      card({
        phase: 'running',
        planWaits: true,
        plan: { ...card().plan!, worksIn: 'checkout' },
        waitsForCheckout: { why: 'taken', by: { taskId: 't7', title: 'Dark mode for Settings' } },
      }),
    )
    expect(await screen.findByText('Waits for Local: Dark mode for Settings is there')).toBeTruthy()
  })

  it('shows the plan as the runtime has it once its copy comes back changed', async () => {
    const plan = card().plan!
    const kept = items.card(card({ plan }), 'c0')
    const getCoordinator = vi.fn(async () => coordinatorSnapshot({ items: [kept] }))
    const { client, emit } = fakeClient({ getCoordinator })
    withServices(<Project />, client)
    // Skipping the review is in its dropdown.
    await userEvent.click(await screen.findByRole('button', { name: /^Review: gpt-5\.2-codex/ }))
    await userEvent.click(await screen.findByRole('button', { name: 'Skip the review' }))
    await waitFor(() => expect(client.changePlan).toHaveBeenCalledTimes(1))
    expect(await screen.findByRole('button', { name: 'Add back: Review' })).toBeTruthy()
    // The runtime kept the review after all, and gave it to Claude Code: its copy of the card has the plan so, and shows
    // once the store reads it again.
    const keptBy = card({
      plan: { ...plan, steps: plan.steps.map((step) => (step.key === 'review' ? { ...step, agentId: 'claude-code' } : step)) },
    })
    getCoordinator.mockResolvedValue(coordinatorSnapshot({ items: [items.card(keptBy, 'c0')] }))
    act(() => emit(changed('thread_item', 'c0', 'thc')))
    expect(await screen.findByRole('button', { name: /^Review: Claude Code/ })).toBeTruthy()
    expect(client.getThreadItem).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: 'Add back: Review' })).toBeNull()
    expect(screen.queryByRole('button', { name: /^Review: gpt-5\.2-codex/ })).toBeNull()
  })
})

describe('the Talk room’s composer when Althar doesn’t take what was said', () => {
  it('keeps the agent picked to take over, with the words back in the composer', async () => {
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () =>
        coordinatorSnapshot({ session: { ...session, turnRunning: true }, items: [items.tool({ status: 'in_progress' })] }),
      ),
      switchAgent: vi.fn(async () => {
        throw new ApiError({ reason: 'NoAccount', message: 'No signed-in account is available.' })
      }),
    })
    withServices(<Project />, client)
    const composer = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the coordinator' })
    await userEvent.click(await screen.findByRole('button', { name: 'Coordinator: Claude Code default Medium' }))
    await userEvent.click(screen.getByRole('radio', { name: /gpt-5\.2-codex, via Codex/ }))
    await userEvent.keyboard('{Escape}')
    await userEvent.type(composer, 'Plan it{Enter}')
    await waitFor(() => expect(client.switchAgent).toHaveBeenCalledTimes(1))
    await waitFor(() => expect((composer as HTMLTextAreaElement).value).toBe('Plan it'))
    expect(await screen.findByText(/gpt-5\.2-codex takes over from Claude Code default when you send\./)).toBeTruthy()
  })

  it('leaves a queued message where it is when the coordinator already has it, and sends one dictated as dictated again', async () => {
    const spoken = items.you('Rename the flag', { state: 'queued', interrupting: false, dictated: true })
    const taken = items.you('Ship it', { state: 'queued', interrupting: false })
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () =>
        coordinatorSnapshot({ session: { ...session, turnRunning: true }, items: [spoken, taken, items.tool({ status: 'in_progress' })] }),
      ),
      takeBack: vi.fn(async ({ itemId }: { itemId: string }) => {
        if (itemId === taken.id) throw new ApiError({ reason: 'AlreadyDelivered', message: 'The agent already has that message.' })
      }),
    })
    withServices(<Project />, client)
    const composer = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the coordinator' })
    const queue = screen.getByRole('region', { name: '2 queued' })
    const [first, second] = within(queue).getAllByRole('button', { name: 'Edit' })
    await userEvent.click(second as HTMLElement)
    expect(await screen.findByRole('alert')).toHaveProperty('textContent', expect.stringContaining('already has that message'))
    expect((composer as HTMLTextAreaElement).value).toBe('')
    await userEvent.click(first as HTMLElement)
    await waitFor(() => expect((composer as HTMLTextAreaElement).value).toBe('Rename the flag'))
    await userEvent.type(composer, '{Enter}')
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({ threadId: 'thc', body: 'Rename the flag', disposition: 'after_current', dictated: true }),
    )
  })

  it('sends a queued message to the coordinator now, a dictated one as dictated, out of the queue', async () => {
    const spoken = items.you('Rename the flag', { state: 'queued', interrupting: false, dictated: true })
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () =>
        coordinatorSnapshot({ session: { ...session, turnRunning: true }, items: [spoken, items.tool({ status: 'in_progress' })] }),
      ),
    })
    withServices(<Project />, client)
    await userEvent.click(await screen.findByRole('button', { name: 'Send now' }))
    expect(client.takeBack).toHaveBeenCalledWith({ itemId: spoken.id })
    await waitFor(() =>
      expect(client.send).toHaveBeenCalledWith({
        threadId: 'thc',
        body: 'Rename the flag',
        disposition: 'interrupt_and_continue',
        dictated: true,
      }),
    )
  })
})

describe('the Talk room’s composer while another agent takes over', () => {
  it('keeps the agent taking over in the picker while its switch is on its way, moves a pick made then to it, and asks for the switch once', async () => {
    let landed = false
    let effort: string | null = null
    // Once the runtime has the switch, the thread says Codex takes over, as the runtime does the moment the agent going out lets
    // go, on the effort it was last set to.
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () =>
        coordinatorSnapshot({
          session: landed
            ? { ...session, held: false, handover: true, nextLead: { agentId: 'codex', model: 'gpt-5.2-codex', effort } }
            : { ...session, turnRunning: true },
          items: [items.tool({ status: 'in_progress' })],
        }),
      ),
      setEffort: vi.fn(async (input: { readonly effort: string }) => {
        effort = input.effort
      }),
    })
    let release: () => void = () => {}
    vi.mocked(client.switchAgent).mockImplementationOnce(() => new Promise<string>((resolve) => (release = () => resolve('s2'))))
    withServices(<Project />, client)
    const composer = await screen.findByRole('textbox', { name: 'Add to the queue, or interrupt the coordinator' })
    await userEvent.click(await screen.findByRole('button', { name: 'Coordinator: Claude Code default Medium' }))
    await userEvent.click(screen.getByRole('radio', { name: /gpt-5\.2-codex, via Codex/ }))
    await userEvent.keyboard('{Escape}')
    await userEvent.type(composer, 'Over to you{Enter}')
    await waitFor(() => expect(client.switchAgent).toHaveBeenCalledTimes(1))
    // The switch is open: the picker is on the agent taking over, not the one going out, and a pick on it is for it.
    await userEvent.click(await screen.findByRole('button', { name: /^Coordinator: gpt-5\.2-codex/ }))
    await userEvent.click(await screen.findByRole('radio', { name: 'Extra high' }))
    await userEvent.keyboard('{Escape}')
    expect(await screen.findByRole('button', { name: 'Coordinator: gpt-5.2-codex Extra high' })).toBeTruthy()
    // Said again meanwhile, it is not another switch.
    await userEvent.type(composer, 'And this{Enter}')
    await waitFor(() => expect(client.send).toHaveBeenCalledWith({ threadId: 'thc', body: 'And this', disposition: 'after_current' }))
    expect(client.switchAgent).toHaveBeenCalledTimes(1)
    expect(client.setEffort).not.toHaveBeenCalled()
    landed = true
    release()
    await waitFor(() => expect(client.setEffort).toHaveBeenCalledWith({ threadId: 'thc', agentId: 'codex', effort: 'extra-high' }))
    expect(client.switchAgent).toHaveBeenCalledTimes(1)
    // And the picker keeps saying it once the runtime has it.
    expect(await screen.findByRole('button', { name: 'Coordinator: gpt-5.2-codex Extra high' })).toBeTruthy()
  })
})

describe('a run, in the list Run opens', () => {
  it('opens where it answers in the person’s browser, and nothing over the composer says it', async () => {
    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    const launch = {
      id: 'proc_1',
      taskId: null,
      runnableId: 'rnbl_dev',
      where: 'main',
      command: 'npm run dev',
      url: 'http://localhost:5199/',
      startedAt: '2026-10-10T09:00:00.000Z',
      ended: null,
    }
    const runnables = [
      { id: 'rnbl_dev', name: null, command: 'npm run dev', repository: 'kestrel', own: true, from: 'repository' as const },
    ]
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => coordinatorSnapshot({ runnables, launches: [launch] })) })
    withServices(<Project />, client)
    await userEvent.click(await screen.findByRole('button', { name: /^Run\s*1 running$/ }))
    const list = within(await screen.findByRole('dialog', { name: 'What it runs' }))
    await userEvent.click(list.getByRole('button', { name: 'localhost:5199' }))
    expect(open).toHaveBeenCalledWith('http://localhost:5199/', '_blank')
    open.mockRestore()
    expect(screen.queryByRole('button', { name: /^Running/ })).toBeNull()
  })
})

describe('a page beside the coordinator’s conversation', () => {
  it('gives the right side back to the board when it closes', async () => {
    forgetPages()
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.says('See [the docs](http://localhost:5173/docs).')] })),
    })
    const host = fakeHost({ pages: fakePagesHost() })
    render(
      <ServicesProvider value={servicesFor(client, host)}>
        <Project room={Room.Both} />
      </ServicesProvider>,
    )
    expect(await screen.findByRole('separator', { name: 'Width of the conversation' })).toBeTruthy()
    await userEvent.click(await screen.findByRole('link', { name: /the docs/ }))
    await waitFor(() => expect(screen.queryByRole('separator', { name: 'Width of the conversation' })).toBeNull())
    expect(pages.where('p1')).toBe('beside')
    act(() => pages.hide('p1'))
    expect(await screen.findByRole('separator', { name: 'Width of the conversation' })).toBeTruthy()
  })

  it('brings the board back after the window reloaded with the page open', async () => {
    forgetPages()
    window.localStorage.setItem('althar.before.p1', 'both')
    const { client } = fakeClient({ getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.says('Ready.')] })) })
    render(
      <ServicesProvider value={servicesFor(client, fakeHost({ pages: fakePagesHost() }))}>
        <Project room={Room.Talk} />
      </ServicesProvider>,
    )
    await screen.findByText('Ready.')
    act(() => pages.place('p1', 'beside'))
    expect(screen.queryByRole('separator', { name: 'Width of the conversation' })).toBeNull()
    act(() => pages.hide('p1'))
    expect(await screen.findByRole('separator', { name: 'Width of the conversation' })).toBeTruthy()
  })
})

describe('the conversation beside the board', () => {
  it('is as wide as the person left it, or as it starts where what was kept is too narrow', async () => {
    window.localStorage.setItem('althar.both', '400')
    const { client } = fakeClient()
    const kept = withServices(<Project room={Room.Both} />, client)
    expect((await screen.findByRole('separator', { name: 'Width of the conversation' })).getAttribute('aria-valuenow')).toBe('400')
    kept.unmount()
    window.localStorage.setItem('althar.both', '200')
    withServices(<Project room={Room.Both} />, client)
    expect((await screen.findByRole('separator', { name: 'Width of the conversation' })).getAttribute('aria-valuenow')).not.toBe('200')
  })

  /** The window `width` wide, the coordinator naming a file; its peek with no Open beside, and the name pressed: the panel's edge. */
  const openBeside = async (width: number) => {
    window.localStorage.removeItem('althar.both')
    window.localStorage.setItem('althar.bench', '420')
    Object.defineProperty(window, 'innerWidth', { configurable: true, value: width })
    const retry: CodeFound = {
      kind: 'file',
      name: 'src/retry.ts:2',
      path: 'src/retry.ts',
      line: 2,
      byName: false,
      bytes: 40,
      lines: 3,
      content: 'text',
      changed: null,
      since: null,
    }
    const { client } = fakeClient({
      getCoordinator: vi.fn(async () => coordinatorSnapshot({ items: [items.says('The retry is in `src/retry.ts:2`.')] })),
      findCode: vi.fn(async ({ messages }: { messages: ReadonlyArray<unknown> }) => ({
        place: { kind: 'default' as const, repositories: [{ slug: 'kestrel', name: 'kestrel', branch: 'main' }] },
        messages: messages.map(() => ({ found: [retry] })),
      })),
      readCode: vi.fn(async ({ path }: { path: string }) => ({
        path,
        text: 'export function retry() {\n  return 3\n}\n',
        from: 1,
        total: 3,
        cut: false,
      })),
    })
    withServices(<Project room={Room.Both} />, client)
    const name = await screen.findByRole('button', { name: 'Open src/retry.ts:2' })
    await userEvent.hover(name)
    const peek = await screen.findByRole('dialog', { name: 'src/retry.ts:2' })
    await waitFor(() => expect(peek.textContent).toContain('return 3'))
    expect(within(peek).queryByRole('button', { name: 'Open beside' })).toBeNull()
    await userEvent.click(name)
    const panel = await screen.findByRole('complementary', { name: 'retry.ts' })
    await waitFor(() => expect(panel.textContent).toContain('return 3'))
    return within(panel.closest('[data-workbench]') as HTMLElement).getByRole('separator', { name: 'Width of the panel' })
  }

  it('opens a file the coordinator names over the board, against the conversation, as wide as it was left', async () => {
    try {
      const edge = await openBeside(1600)
      expect(edge.getAttribute('aria-valuenow')).toBe('420')
      // Dragged no wider than leaves a lane of the board beside it.
      expect(edge.getAttribute('aria-valuemax')).toBe(String(1600 - 560 - 240))
    } finally {
      Object.defineProperty(window, 'innerWidth', { configurable: true, value: 1024 })
    }
  })

  it('in a small window, opens it over the whole board to the window’s edge, not in the middle with a sliver of board beside it', async () => {
    const edge = await openBeside(1024)
    // The conversation as wide as leaves the board its room; the file, all the rest.
    expect(edge.getAttribute('aria-valuenow')).toBe(String(1024 - 544))
    expect(edge.getAttribute('aria-valuemax')).toBe(String(1024 - 544))
  })
})

describe('what the front page makes of trackers', () => {
  const issueTask = (key: string, url: string, product: 'linear' | 'jira_dc' = 'linear') => ({
    ...card(),
    state: 'done' as const,
    phase: 'settled' as const,
    createdAt: '2026-10-01T09:00:00.000Z',
    settledAt: '2026-10-01T09:00:00.000Z',
    changed: null,
    here: [],
    issue: { product, key, title: 't', url },
  })

  it('has no host for no address, and a space only where an issue’s link gives one', () => {
    expect(hostNameOf(null)).toBeNull()
    expect(trackerUrlOf('linear', 'KES', 'https://linear.app/')).toBeNull()
    expect(trackerUrlOf('jira_dc', 'OPS', 'https://jira.northwind.io/browse/OPS-12')).toBe('https://jira.northwind.io/browse/OPS')
    expect(trackerUrlOf('trello', 'ABC', 'https://trello.com/c/xyz/12-card')).toBe('https://trello.com')
  })

  it('counts a tracker whose issue’s link isn’t an address, and lists it with no host and nothing to open', () => {
    const list = { ...connectionList, products: [...connectionList.products] }
    const trackers = trackersOf([issueTask('KES-1', 'not an address'), issueTask('KES-2', 'not an address')], list)
    expect(trackers).toEqual([{ product: 'linear', at: null, key: 'KES', url: null, connections: [] }])
    const parts = partsOf({ repositories: [], names: [], host: null, trackers, open: vi.fn() })
    expect(parts).toEqual([expect.objectContaining({ id: 'tracker:linear:::KES' })])
    expect(parts[0]).not.toHaveProperty('onOpen')
  })
})
